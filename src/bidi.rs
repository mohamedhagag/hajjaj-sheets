//! Right-to-left text on top of egui.
//!
//! egui shapes a run of Arabic correctly but lays runs out left to right in logical order.
//! Here the Unicode Bidirectional Algorithm decides the visual order, and each run becomes
//! its own layout section so the shaper never joins or re-orders across them.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    text::{LayoutJob, LayoutSection},
    Color32, Galley, TextFormat, Ui,
};
use unicode_bidi::{bidi_class, BidiClass, BidiInfo, Level};

pub fn is_rtl_char(c: char) -> bool {
    c as u32 >= 0x590 && matches!(bidi_class(c), BidiClass::R | BidiClass::AL)
}

pub fn has_rtl(s: &str) -> bool {
    !s.is_ascii() && s.chars().any(is_rtl_char)
}

/// Direction of the first strongly directional character.
pub fn is_rtl(s: &str) -> bool {
    if s.is_ascii() {
        return false;
    }
    s.chars()
        .find_map(|c| match bidi_class(c) {
            BidiClass::L => Some(false),
            BidiClass::R | BidiClass::AL => Some(true),
            _ => None,
        })
        .unwrap_or(false)
}

fn mirror(c: char) -> char {
    const P: &[(char, char)] = &[('(', ')'), ('[', ']'), ('{', '}'), ('<', '>'), ('«', '»'), ('‹', '›'), ('≤', '≥')];
    P.iter().find_map(|&(a, b)| if c == a { Some(b) } else if c == b { Some(a) } else { None }).unwrap_or(c)
}

/// A piece of one line in visual order.
#[derive(Debug, PartialEq)]
pub struct Piece {
    pub range: Range<usize>, // bytes of the original line
    pub text: String,
    /// Belongs to a right-to-left run, so its first character is its rightmost.
    pub odd: bool,
    joined: bool,
}

/// Splits one line (no newlines) into pieces, left to right as displayed.
pub fn pieces(line: &str, rtl_base: bool) -> Vec<Piece> {
    let base = if rtl_base { Level::rtl() } else { Level::ltr() };
    let info = BidiInfo::new(line, Some(base));
    let Some(para) = info.paragraphs.first() else { return vec![] };
    let (levels, runs) = info.visual_runs(para, para.range.clone());
    let mut out = vec![];
    for run in runs {
        if !levels[run.start].is_rtl() {
            out.push(Piece { text: line[run.clone()].to_string(), range: run, odd: false, joined: false });
            continue;
        }
        let mut segs: Vec<Piece> = vec![];
        for (i, c) in line[run.clone()].char_indices() {
            let r = run.start + i..run.start + i + c.len_utf8();
            // Letters stay together, with their marks, for the shaper to join.
            let letter = is_rtl_char(c);
            let mark = matches!(bidi_class(c), BidiClass::NSM | BidiClass::BN);
            match segs.last_mut() {
                Some(p) if p.joined && (letter || mark) => {
                    p.range.end = r.end;
                    p.text.push(c);
                }
                _ if letter => segs.push(Piece { range: r, text: c.into(), odd: true, joined: true }),
                _ => segs.push(Piece { range: r, text: mirror(c).into(), odd: true, joined: false }),
            }
        }
        out.extend(segs.into_iter().rev());
    }
    out
}

/// For labels: egui draws the returned string in the right order.
pub fn visual(s: &str) -> String {
    if !has_rtl(s) {
        return s.to_string();
    }
    let lines: Vec<String> = s
        .split('\n')
        .map(|l| pieces(l, is_rtl(l)).into_iter().map(|p| p.text).collect())
        .collect();
    lines.join("\n")
}

/// Appends one display line of a cell to a layout job.
pub fn append_line(job: &mut LayoutJob, line: &str, rtl_base: bool, format: &TextFormat) {
    if !has_rtl(line) {
        job.append(line, 0.0, format.clone());
        return;
    }
    for p in pieces(line, rtl_base) {
        // Not `append`: it merges pieces of one format, which are then shaped as one run and
        // turned round again when a single font has both Arabic and Latin letters.
        let start = job.text.len();
        job.text.push_str(&p.text);
        job.sections.push(LayoutSection {
            leading_space: 0.0,
            byte_range: start.into()..job.text.len().into(),
            format: format.clone(),
        });
    }
}

/// A single-line galley for text editing: drawn in visual order while its glyph list stays in
/// logical order, one entry per character, so egui's caret and hit-testing keep working.
pub fn edit_galley(ui: &Ui, text: &str, colors: &[(Range<usize>, Color32)], format: &TextFormat) -> Arc<Galley> {
    let rtl_base = is_rtl(text);
    let pcs = pieces(text, rtl_base);
    let mut job = LayoutJob { break_on_newline: false, ..Default::default() };
    job.wrap.max_width = f32::INFINITY;
    for p in &pcs {
        let start = job.text.len();
        job.text.push_str(&p.text);
        let color = colors.iter().find(|(r, _)| r.contains(&p.range.start)).map_or(format.color, |x| x.1);
        job.sections.push(LayoutSection {
            leading_space: 0.0,
            byte_range: (start.into())..(job.text.len().into()),
            format: TextFormat { color, ..format.clone() },
        });
    }
    // Where each piece starts and ends, from the widths of its prefixes.
    let mut xs = vec![0.0f32];
    for p in &pcs {
        let w = ui.painter().layout_no_wrap(p.text.clone(), format.font_id.clone(), format.color).size().x;
        xs.push(xs.last().unwrap() + w);
    }
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let mut g = Galley::clone(&galley);
    let Some(placed) = g.rows.first_mut() else { return galley };
    let row = Arc::make_mut(&mut placed.row);
    let Some(proto) = row.glyphs.first().copied() else { return galley };
    let total = row.size.x;
    let mut carets: Vec<(usize, f32, f32)> = vec![]; // byte, caret x, width
    for (i, p) in pcs.iter().enumerate() {
        let (x0, x1) = (xs[i].min(total), xs[i + 1].min(total));
        let n = p.text.chars().count().max(1) as f32;
        let step = (x1 - x0) / n;
        for (k, (b, _)) in text[p.range.clone()].char_indices().enumerate() {
            let k = k as f32;
            let x = if p.odd { x1 - k * step } else { x0 + k * step };
            carets.push((p.range.start + b, x, step));
        }
    }
    carets.sort_by_key(|c| c.0);
    row.glyphs = carets
        .iter()
        .map(|&(b, x, w)| {
            let mut gl = proto;
            gl.chr = text[b..].chars().next().unwrap_or(' ');
            gl.pos.x = x;
            gl.advance_width = w;
            gl
        })
        .collect();
    if rtl_base {
        // The caret after the last character sits at the left edge.
        let mut end = proto;
        end.chr = ' ';
        end.pos.x = 0.0;
        end.advance_width = 0.0;
        row.glyphs.push(end);
    }
    Arc::new(g)
}

/// The character index whose caret is nearest to `x` (egui assumes left-to-right order).
pub fn caret_at(g: &Galley, x: f32) -> usize {
    let Some(row) = g.rows.first() else { return 0 };
    let x = x - row.pos.x;
    let mut best = (f32::INFINITY, 0);
    let ends = std::iter::once((row.glyphs.len(), row.size.x));
    for (i, gx) in row.glyphs.iter().enumerate().map(|(i, g)| (i, g.pos.x)).chain(ends) {
        let d = (gx - x).abs();
        if d < best.0 {
            best = (d, i);
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vis(s: &str) -> Vec<String> {
        pieces(s, is_rtl(s)).into_iter().map(|p| p.text).collect()
    }

    #[test]
    fn arabic_words_run_right_to_left() {
        assert_eq!(vis("مرحبا بالعالم"), ["بالعالم", " ", "مرحبا"]);
    }

    #[test]
    fn numbers_and_latin_keep_their_order_inside_arabic() {
        assert_eq!(vis("فاتورة 2026 ABC"), ["ABC", " ", "2026", " ", "فاتورة"]);
        assert_eq!(vis("Total إجمالي"), ["Total ", "إجمالي"]);
    }

    #[test]
    fn pieces_are_shaped_separately() {
        let mut job = LayoutJob::default();
        append_line(&mut job, "EG مقاولات", false, &TextFormat::default());
        append_line(&mut job, "اسم الشركة", true, &TextFormat::default());
        assert_eq!(job.sections.len(), 5);
        assert_eq!(job.text, "EG مقاولاتالشركة اسم");
    }

    #[test]
    fn brackets_are_mirrored() {
        assert_eq!(vis("(نص)"), ["(", "نص", ")"]);
    }

    #[test]
    fn direction_comes_from_the_first_strong_character() {
        assert!(is_rtl("12 ريال"));
        assert!(!is_rtl("SAR ريال"));
        assert!(!is_rtl("123"));
    }
}
