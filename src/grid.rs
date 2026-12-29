//! The sheet itself: geometry, painting, mouse and keyboard.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use eframe::egui::{
    self, pos2, vec2, Align, Color32, Context, CursorIcon, Event, FontId, Key, Pos2, Rect, Sense,
    Shape, Stroke, StrokeKind, TextFormat, Ui, Vec2,
};
use egui_phosphor::regular as ph;
use ironcalc_base::cell::CellValue;
use ironcalc_base::cf_types::{CfDataBar, CfIcon, CfRating, Icon};
use ironcalc_base::types::{
    BorderItem, BorderStyle, CellType, HorizontalAlignment as H, Style, Theme, VerticalAlignment as V,
};

use crate::app::{App, Cmd};
use crate::bidi;
use crate::carry::col_name;
use crate::doc::{Doc, PasteKind, Res, COL_PX, MAX_COL, MAX_ROW, ROW_PX};
use crate::theme::Pal;

const HEADER_H: f32 = 22.0;
const BAR: f32 = 12.0;

// ------------------------------------------------------------------ geometry

/// Positions of rows or columns: a default size plus sorted exceptions.
#[derive(Default)]
pub struct Axis {
    default: f64,
    max: i32,
    /// index, size, accumulated difference from the default up to and including it
    ex: Vec<(i32, f64, f64)>,
}

impl Axis {
    fn new(default: f64, max: i32, mut items: Vec<(i32, f64)>) -> Axis {
        items.sort_by_key(|x| x.0);
        items.dedup_by_key(|x| x.0);
        let mut acc = 0.0;
        let ex = items
            .into_iter()
            .map(|(i, s)| {
                acc += s - default;
                (i, s, acc)
            })
            .collect();
        Axis { default, max, ex }
    }
    pub fn size(&self, i: i32) -> f64 {
        self.ex.binary_search_by_key(&i, |x| x.0).map_or(self.default, |k| self.ex[k].1)
    }
    /// Offset of the leading edge of item `i` (1-based).
    pub fn start(&self, i: i32) -> f64 {
        let k = self.ex.partition_point(|x| x.0 < i);
        (i - 1) as f64 * self.default + if k > 0 { self.ex[k - 1].2 } else { 0.0 }
    }
    /// The visible item containing an offset.
    pub fn at(&self, px: f64) -> i32 {
        let (mut lo, mut hi) = (1, self.max);
        while lo < hi {
            let mid = lo + (hi - lo + 1) / 2;
            if self.start(mid) <= px { lo = mid } else { hi = mid - 1 }
        }
        lo
    }
    fn visible(&self, from: f64, to: f64, max_index: i32) -> Vec<i32> {
        let mut v = vec![];
        let from = from.max(0.0);
        let mut i = self.at(from);
        let mut px = self.start(i);
        let mut k = self.ex.partition_point(|x| x.0 < i);
        // Counts up, rather than looking up the item at each position: rounding could then
        // find the same item again, for ever.
        while (px < to || (v.is_empty() && from < to)) && i <= max_index.min(self.max) {
            let s = match self.ex.get(k) {
                Some(x) if x.0 == i => {
                    k += 1;
                    x.1
                }
                _ => self.default,
            };
            if s > 0.0 {
                v.push(i);
            }
            px += s;
            i += 1;
        }
        v
    }
    /// The next item in a direction, skipping hidden ones.
    pub fn step(&self, i: i32, d: i32) -> i32 {
        let mut j = i + d;
        while (1..=self.max).contains(&j) && self.size(j) == 0.0 {
            j += d;
        }
        if (1..=self.max).contains(&j) { j } else { i }
    }
}

/// Where things are on screen this frame.
#[derive(Clone, Copy)]
pub struct Geo {
    pub cells: Rect,
    pub z: f64,
    pub fr: i32,
    pub fc: i32,
    pub fw: f64,
    pub fh: f64,
    pub scroll: [f64; 2],
    pub rtl: bool,
    ppp: f32,
}

impl Geo {
    fn lx(&self, cols: &Axis, c: i32) -> f64 {
        cols.start(c) * self.z - if c > self.fc { self.scroll[0] * self.z } else { 0.0 }
    }
    fn ly(&self, rows: &Axis, r: i32) -> f64 {
        rows.start(r) * self.z - if r > self.fr { self.scroll[1] * self.z } else { 0.0 }
    }
    /// Distance from the leading side, flipped for right-to-left sheets.
    fn sx(&self, l: f64) -> f32 {
        let l = (l * self.ppp as f64).round() as f32 / self.ppp;
        if self.rtl { self.cells.right() - l } else { self.cells.left() + l }
    }
    fn sy(&self, l: f64) -> f32 {
        self.cells.top() + (l * self.ppp as f64).round() as f32 / self.ppp
    }
    pub fn rect(&self, rows: &Axis, cols: &Axis, r: [i32; 4]) -> Rect {
        let big = 40_000.0;
        let end = |i: i32, a: &Axis, f: i32, s: f64| {
            a.start(i + 1) * self.z - if i > f { s * self.z } else { 0.0 }
        };
        let (x0, x1) = (self.lx(cols, r[1]), end(r[3], cols, self.fc, self.scroll[0]));
        let (y0, y1) = (self.ly(rows, r[0]), end(r[2], rows, self.fr, self.scroll[1]));
        let (a, b) = (self.sx(x0.clamp(-big, big)), self.sx(x1.clamp(-big, big)));
        Rect::from_min_max(
            pos2(a.min(b), self.sy(y0.clamp(-big, big))),
            pos2(a.max(b), self.sy(y1.clamp(-big, big))),
        )
    }
    fn hit_col(&self, cols: &Axis, x: f32) -> i32 {
        let l = if self.rtl { self.cells.right() - x } else { x - self.cells.left() } as f64;
        let l = if l < self.fw { l } else { l + self.scroll[0] * self.z };
        cols.at((l / self.z).max(0.0))
    }
    fn hit_row(&self, rows: &Axis, y: f32) -> i32 {
        let l = (y - self.cells.top()) as f64;
        let l = if l < self.fh { l } else { l + self.scroll[1] * self.z };
        rows.at((l / self.z).max(0.0))
    }
}

// --------------------------------------------------------------------- cache

pub struct CStyle {
    font: String,
    size: f32,
    b: bool,
    i: bool,
    u: bool,
    strike: bool,
    color: Option<Color32>,
    fill: Option<Color32>,
    /// top, right, bottom, left
    borders: [Option<(BorderStyle, Color32)>; 4],
    h: H,
    v: V,
    wrap: bool,
    num_fmt: String,
}

pub struct CView {
    text: String,
    st: Rc<CStyle>,
    align: Align,
    /// Indent steps, and a reading direction set in Excel (`true` is right to left).
    indent: u32,
    dir: Option<bool>,
    num: Option<f64>,
    wrap: bool,
    color: Option<Color32>,
    link: bool,
    bar: Option<CfDataBar>,
    icon: Option<CfIcon>,
    rating: Option<CfRating>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Drag {
    None,
    Cells,
    Cols,
    Rows,
    SizeCol(i32, f64, f32),
    SizeRow(i32, f64, f32),
    Fill,
    /// Dragging the selection by its border; grabbed at this offset from its corner.
    Move(i32, i32),
    Point,
    BarX(f32),
    BarY(f32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum On {
    Cells,
    Rows,
    Cols,
}

pub struct FilterPopup {
    pub col: i32,
    pub pos: Pos2,
    pub search: String,
    pub values: Vec<String>,
    pub on: std::collections::BTreeSet<String>,
    pub fresh: bool,
}

pub struct Grid {
    key: (u64, u32),
    cells: HashMap<(i32, i32), Rc<CView>>,
    styles: HashMap<i32, Rc<CStyle>>,
    row_styles: HashMap<i32, i32>,
    pub rows: Axis,
    pub cols: Axis,
    pub geo: Option<Geo>,
    pub reveal: Option<(i32, i32)>,
    pub drag: Drag,
    fill_to: Option<[i32; 4]>,
    move_to: Option<[i32; 4]>,
    menu_on: On,
    pub filter: Option<FilterPopup>,
    used: [i32; 4],
    has_cf: bool,
    pub focus: bool,
    /// Time spent drawing the last frame, for the benchmark.
    pub last_ms: f64,
    /// When and where the button last went down.
    last_press: (f64, Pos2),
}

impl Default for Grid {
    fn default() -> Self {
        Grid {
            key: (0, u32::MAX),
            cells: HashMap::new(),
            styles: HashMap::new(),
            row_styles: HashMap::new(),
            rows: Axis::new(20.0, MAX_ROW, vec![]),
            cols: Axis::new(64.0, MAX_COL, vec![]),
            geo: None,
            reveal: None,
            drag: Drag::None,
            fill_to: None,
            move_to: None,
            menu_on: On::Cells,
            filter: None,
            used: [1; 4],
            has_cf: false,
            focus: true,
            last_ms: 0.0,
            last_press: (f64::NEG_INFINITY, Pos2::ZERO),
        }
    }
}

pub fn hex(s: &str) -> Option<Color32> {
    Color32::from_hex(s).ok()
}

fn color(c: &ironcalc_base::types::Color, t: &Theme) -> Option<Color32> {
    if c.is_none() { None } else { hex(&c.to_rgb(t)) }
}

fn cstyle(st: &Style, t: &Theme) -> CStyle {
    let b = |x: &Option<BorderItem>| {
        x.as_ref().map(|b| (b.style.clone(), color(&b.color, t).unwrap_or(Color32::BLACK)))
    };
    let al = st.alignment.clone().unwrap_or_default();
    // Automatic text (theme colour "dark 1", untinted) should follow the app's dark mode.
    let auto = matches!(st.font.color, ironcalc_base::types::Color::Theme(1, x) if x == 0.0)
        || matches!(&st.font.color, ironcalc_base::types::Color::Rgb(s) if s == "#000000");
    CStyle {
        font: st.font.name.clone(),
        size: st.font.sz as f32,
        b: st.font.b,
        i: st.font.i,
        u: st.font.u,
        strike: st.font.strike,
        color: if auto { None } else { color(&st.font.color, t) },
        fill: color(&st.fill.color, t),
        borders: [b(&st.border.top), b(&st.border.right), b(&st.border.bottom), b(&st.border.left)],
        h: al.horizontal,
        v: al.vertical,
        wrap: al.wrap_text,
        num_fmt: st.num_fmt.clone(),
    }
}

impl Grid {
    pub fn clear(&mut self) {
        self.key.0 = 0;
    }

    /// Rebuilds what depends on the document, only when it changed.
    fn sync(&mut self, doc: &Doc) {
        let s = doc.sheet();
        let ws = doc.ws(s);
        if self.key == (doc.rev, ws.sheet_id) {
            if self.cells.len() > 40_000 {
                self.cells.clear();
            }
            return;
        }
        if self.key.1 != ws.sheet_id {
            self.filter = None;
        }
        self.key = (doc.rev, ws.sheet_id);
        self.cells.clear();
        self.styles.clear();
        self.has_cf = !ws.conditional_formatting.is_empty();
        self.used = doc.used(s);
        self.row_styles = ws.rows.iter().filter(|r| r.custom_format).map(|r| (r.r, r.s)).collect();
        let rows = ws.rows.iter().filter_map(|r| {
            if r.hidden {
                Some((r.r, 0.0))
            } else if r.custom_height || (r.height - 16.0).abs() > 0.01 {
                Some((r.r, r.height * 4.0 / 3.0))
            } else {
                None
            }
        });
        self.rows = Axis::new(20.0, MAX_ROW, rows.collect());
        let mut cols = vec![];
        for c in &ws.cols {
            let px = if c.hidden { 0.0 } else if c.custom_width { c.width * 7.0 } else { continue };
            cols.extend((c.min..=c.max.min(MAX_COL)).map(|i| (i, px)));
        }
        self.cols = Axis::new(64.0, MAX_COL, cols);
    }

    /// `Doc::used` of the current sheet, without going through all its rows every time.
    pub fn used(&mut self, doc: &Doc) -> [i32; 4] {
        self.sync(doc);
        self.used
    }

    fn style_id(&self, doc: &Doc, s: u32, r: i32, c: i32) -> i32 {
        let ws = doc.ws(s);
        match ws.sheet_data.cell(r, c) {
            Some(cell) => cell.get_style(),
            None => self.row_styles.get(&r).copied().unwrap_or_else(|| {
                ws.cols.iter().find(|x| x.min <= c && c <= x.max).and_then(|x| x.style).unwrap_or(0)
            }),
        }
    }

    fn style(&mut self, doc: &Doc, s: u32, r: i32, c: i32) -> Rc<CStyle> {
        let id = self.style_id(doc, s, r, c);
        if let Some(st) = self.styles.get(&id) {
            return st.clone();
        }
        let theme = doc.m.get_theme();
        let st = Rc::new(cstyle(&doc.style_of(s, r, c), &theme));
        self.styles.insert(id, st.clone());
        st
    }

    pub fn cell(&mut self, doc: &Doc, r: i32, c: i32) -> Rc<CView> {
        if let Some(v) = self.cells.get(&(r, c)) {
            return v.clone();
        }
        let s = doc.sheet();
        let mut st = self.style(doc, s, r, c);
        let mut v = CView {
            text: String::new(),
            st: st.clone(),
            align: Align::LEFT,
            indent: 0,
            dir: None,
            num: None,
            wrap: false,
            color: None,
            link: false,
            bar: None,
            icon: None,
            rating: None,
        };
        if self.has_cf {
            if let Ok(x) = doc.m.get_model().get_extended_style_for_cell(s, r, c) {
                st = Rc::new(cstyle(&x.style, &doc.m.get_theme()));
                (v.bar, v.icon, v.rating) = (x.data_bar, x.icon, x.rating);
            }
        }
        if let Some(x) = doc.carry.styles.get(&self.style_id(doc, s, r, c)) {
            v.indent = x.get("indent").unwrap_or(0).min(50);
            v.dir = x.get("readingOrder").map(|o| o == 2);
        }
        if !doc.is_empty(s, r, c) {
            v.text = doc.text(s, r, c);
            let kind = doc.kind(s, r, c);
            if let CellValue::Number(n) = doc.value(s, r, c) {
                v.num = Some(n);
                if st.num_fmt.contains('[') {
                    let f = crate::doc::show_number(n, &st.num_fmt);
                    let named = [0x000000, 0xFFFFFF, 0xFF0000, 0x00A000, 0x0000FF, 0xC0A000, 0xFF00FF];
                    v.color = f.color.and_then(|i| named.get(i as usize)).filter(|x| **x != 0).map(|x: &u32| {
                        Color32::from_rgb((x >> 16) as u8, (x >> 8) as u8, *x as u8)
                    });
                }
            }
            v.align = match (&st.h, kind) {
                (H::Left | H::Justify | H::Fill | H::Distributed, _) => Align::LEFT,
                (H::Center | H::CenterContinuous, _) => Align::Center,
                (H::Right, _) => Align::RIGHT,
                (H::General, CellType::Number) => Align::RIGHT,
                (H::General, CellType::LogicalValue | CellType::ErrorValue) => Align::Center,
                // Text follows its own direction.
                _ if v.dir.unwrap_or_else(|| bidi::is_rtl(&v.text)) => Align::RIGHT,
                _ => Align::LEFT,
            };
            v.wrap = st.wrap && v.num.is_none();
            v.link = doc.ws(s).links.contains_key(&(r, c));
            let hide = v.bar.as_ref().is_some_and(|b| !b.show_value)
                || v.icon.as_ref().is_some_and(|b| !b.show_value)
                || v.rating.as_ref().is_some_and(|b| !b.show_value);
            if hide {
                v.text.clear();
            }
        }
        v.st = st;
        let v = Rc::new(v);
        self.cells.insert((r, c), v.clone());
        v
    }
}

// ------------------------------------------------------------------ painting

fn contrast(bg: Color32) -> Color32 {
    let l = 0.299 * bg.r() as f32 + 0.587 * bg.g() as f32 + 0.114 * bg.b() as f32;
    if l > 140.0 { Color32::from_rgb(0x1C, 0x26, 0x24) } else { Color32::WHITE }
}

fn icon_glyph(i: &Icon) -> &'static str {
    match i {
        Icon::ArrowUp => ph::ARROW_UP,
        Icon::ArrowRight => ph::ARROW_RIGHT,
        Icon::ArrowDown => ph::ARROW_DOWN,
        Icon::ArrowAngleUp => ph::ARROW_UP_RIGHT,
        Icon::ArrowAngleDown => ph::ARROW_DOWN_RIGHT,
        Icon::Circle => ph::CIRCLE,
        Icon::TriangleUp | Icon::TriangleUpFilled => ph::CARET_UP,
        Icon::TriangleDown | Icon::TriangleDownFilled => ph::CARET_DOWN,
        Icon::FlatRectangle => ph::MINUS,
        Icon::Rhombus => ph::DIAMOND,
        Icon::Flag => ph::FLAG,
        Icon::Check => ph::CHECK,
        Icon::Cross => ph::X,
        Icon::Exclamation => ph::WARNING,
        Icon::Star => ph::STAR,
        Icon::Heart => ph::HEART,
        Icon::ThumbsUp => ph::THUMBS_UP,
        Icon::ThumbsDown => ph::THUMBS_DOWN,
    }
}

struct Pen<'a> {
    ctx: &'a Context,
    pal: Pal,
    theme: Theme,
    z: f32,
}

impl App {
    fn format(&mut self, ctx: &Context, st: &CStyle, z: f32, color: Color32, link: bool) -> TextFormat {
        let family = self.fonts.family(ctx, &st.font, st.b, st.i);
        let size = (st.size * z * 4.0 / 3.0).max(2.0);
        let line = Stroke::new((size / 14.0).max(1.0), color);
        TextFormat {
            font_id: FontId::new(size, family),
            color,
            underline: if st.u || link { line } else { Stroke::NONE },
            strikethrough: if st.strike { line } else { Stroke::NONE },
            ..Default::default()
        }
    }

    /// Lays out cell text, wrapped to `wrap` pixels if given. Lines are broken in logical
    /// order and then arranged for display.
    fn layout(&self, ctx: &Context, text: &str, dir: Option<bool>, f: &TextFormat, wrap: Option<f32>, align: Align) -> std::sync::Arc<egui::Galley> {
        let rtl = dir.unwrap_or_else(|| bidi::is_rtl(text));
        let mut job = egui::text::LayoutJob { halign: align, ..Default::default() };
        job.wrap.max_width = f32::INFINITY;
        let Some(w) = wrap else {
            bidi::append_line(&mut job, &text.replace('\n', " "), rtl, f);
            return ctx.fonts_mut(|x| x.layout_job(job));
        };
        if !bidi::has_rtl(text) {
            job.append(text, 0.0, f.clone());
            job.wrap.max_width = w.max(1.0);
            return ctx.fonts_mut(|x| x.layout_job(job));
        }
        let width = |s: &str| ctx.fonts_mut(|x| x.layout_no_wrap(s.into(), f.font_id.clone(), f.color).size().x);
        let space = width(" ");
        let mut first = true;
        let mut emit = |line: &str| {
            if !std::mem::take(&mut first) {
                job.append("\n", 0.0, f.clone());
            }
            bidi::append_line(&mut job, line, rtl, f);
        };
        for para in text.split('\n') {
            let (mut line, mut used) = (String::new(), 0.0);
            for word in para.split(' ') {
                let ww = width(word);
                if !line.is_empty() && used + space + ww > w {
                    emit(&line);
                    line.clear();
                    used = 0.0;
                }
                if !line.is_empty() {
                    line.push(' ');
                    used += space;
                }
                line.push_str(word);
                used += ww;
            }
            emit(&line);
        }
        ctx.fonts_mut(|x| x.layout_job(job))
    }

    fn cell_height(&mut self, ctx: &Context, r: i32, c: i32) -> f64 {
        let v = self.grid.cell(&self.doc, r, c);
        if v.text.is_empty() {
            return 0.0;
        }
        let f = self.format(ctx, &v.st, 1.0, Color32::BLACK, false);
        let wrap = v.wrap.then(|| (self.grid.cols.size(c) - 5.0) as f32);
        (self.layout(ctx, &v.text, v.dir, &f, wrap, Align::LEFT).size().y + 2.0) as f64
    }

    /// Makes rows tall enough for their text; never shrinks them.
    pub fn grow_rows(&mut self, ctx: &Context, r: [i32; 4]) {
        self.grid.sync(&self.doc);
        let s = self.doc.sheet();
        let r = self.doc.clamp(s, r);
        let mut set = vec![];
        for row in r[0]..=r[2].min(r[0] + 2000) {
            let need = (r[1]..=r[3].min(r[1] + 200))
                .filter(|c| !self.doc.ws(s).is_covered_cell(row, *c) && self.doc.ws(s).merged_cell_containing(row, *c).is_none())
                .collect::<Vec<_>>()
                .into_iter()
                .map(|c| self.cell_height(ctx, row, c))
                .fold(0.0, f64::max);
            let now = self.grid.rows.size(row);
            if now > 0.0 && need > now + 0.5 {
                set.push((row, need.ceil().min(545.0)));
            }
        }
        if !set.is_empty() {
            let r = self.doc.tx(|t| {
                for (row, h) in set {
                    t.style(|m| m.set_rows_height(s, row, row, h / ROW_PX))?;
                }
                Ok(())
            });
            self.check(r);
        }
    }

    pub fn autofit_rows(&mut self, ctx: &Context, a: i32, b: i32) -> Res {
        self.grid.sync(&self.doc);
        let s = self.doc.sheet();
        let u = self.doc.used(s);
        let mut set = vec![];
        for row in a..=b.min(u[2].max(a)) {
            let h = (u[1]..=u[3])
                .filter(|c| self.doc.ws(s).merged_cell_containing(row, *c).is_none())
                .collect::<Vec<_>>()
                .into_iter()
                .map(|c| self.cell_height(ctx, row, c))
                .fold(20.0, f64::max);
            set.push((row, h.ceil().min(545.0)));
        }
        self.doc.tx(|t| {
            for (row, h) in set {
                t.style(|m| m.set_rows_height(s, row, row, h / ROW_PX))?;
            }
            Ok(())
        })
    }

    pub fn autofit_cols(&mut self, ctx: &Context, a: i32, b: i32) -> Res {
        self.grid.sync(&self.doc);
        let s = self.doc.sheet();
        let u = self.doc.used(s);
        let mut set = vec![];
        for c in a..=b.min(u[3].max(a)) {
            let mut w: f32 = 0.0;
            // Long sheets are sampled from the top; measuring a million rows helps nobody.
            for row in u[0]..=u[2].min(u[0] + 5000) {
                if self.doc.is_empty(s, row, c) || self.doc.ws(s).merged_cell_containing(row, c).is_some() {
                    continue;
                }
                let v = self.grid.cell(&self.doc, row, c);
                let f = self.format(ctx, &v.st, 1.0, Color32::BLACK, false);
                for line in v.text.split('\n') {
                    w = w.max(self.layout(ctx, line, v.dir, &f, None, Align::LEFT).size().x);
                }
            }
            if w > 0.0 {
                set.push((c, (w as f64 + 9.0).ceil().min(1790.0)));
            }
        }
        self.doc.tx(|t| {
            for (c, w) in set {
                t.style(|m| m.set_columns_width(s, c, c, w / COL_PX))?;
            }
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_pane(&mut self, p: &egui::Painter, g: &Geo, clip: Rect, rs: &[i32], cs: &[i32], pen: &Pen) {
        let (Some(&r0), Some(&r1), Some(&c0), Some(&c1)) = (rs.first(), rs.last(), cs.first(), cs.last()) else {
            return;
        };
        let p = p.with_clip_rect(clip);
        let pal = pen.pal;
        let px = 1.0 / g.ppp;
        let s = self.doc.sheet();
        let grid_on = self.doc.ws(s).show_grid_lines;
        p.rect_filled(clip, 0.0, pal.cell);

        // Where a row or column ends; lines sit on the last pixel, like Excel's.
        let xe = |a: &App, c: i32| {
            let r = g.rect(&a.grid.rows, &a.grid.cols, [r0, c, r0, c]);
            if g.rtl { r.left() + px / 2.0 } else { r.right() - px / 2.0 }
        };
        let ye = |a: &App, r: i32| g.rect(&a.grid.rows, &a.grid.cols, [r, c0, r, c0]).bottom() - px / 2.0;
        if grid_on {
            let st = Stroke::new(px, pal.grid);
            for &c in cs {
                p.vline(xe(self, c), clip.y_range(), st);
            }
            for &r in rs {
                p.hline(clip.x_range(), ye(self, r), st);
            }
        }

        let merges: Vec<[i32; 4]> = self
            .doc
            .ws(s)
            .merged_cells
            .iter()
            .filter(|m| m.intersects(r0, c0, c1 - c0 + 1, r1 - r0 + 1))
            .map(|m| [m.row, m.column, m.last_row(), m.last_column()])
            .collect();
        let mut covered = HashSet::new();
        for m in &merges {
            for r in m[0].max(r0)..=m[2].min(r1) {
                for c in m[1].max(c0)..=m[3].min(c1) {
                    covered.insert((r, c));
                }
            }
        }

        // Every box to draw: plain cells, then merged ones.
        let mut boxes: Vec<([i32; 4], bool)> = vec![];
        for &r in rs {
            for &c in cs {
                if !covered.contains(&(r, c)) {
                    boxes.push(([r, c, r, c], false));
                }
            }
        }
        boxes.extend(merges.iter().map(|m| (*m, true)));

        let mut lines: Vec<(Rect, Rc<CView>)> = vec![];
        let mut texts: Vec<([i32; 4], Rect, Rc<CView>)> = vec![];
        for (b, merged) in boxes {
            let v = self.grid.cell(&self.doc, b[0], b[1]);
            let rect = g.rect(&self.grid.rows, &self.grid.cols, b);
            let inner = Rect::from_min_max(rect.min - vec2(if g.rtl { 0.0 } else { px }, px), rect.max + vec2(if g.rtl { px } else { 0.0 }, 0.0));
            if let Some(f) = v.st.fill {
                p.rect_filled(inner, 0.0, f);
            } else if merged {
                p.rect_filled(Rect::from_min_max(rect.min, rect.max - vec2(px, px)), 0.0, pal.cell);
            }
            if let Some(bar) = &v.bar {
                self.paint_bar(&p, rect, bar, &pen.theme, g.rtl);
            }
            if merged {
                // Each covered cell keeps its own outer border.
                for r in b[0]..=b[2] {
                    for c in [b[1], b[3]] {
                        let v = self.grid.cell(&self.doc, r, c);
                        if v.st.borders.iter().any(Option::is_some) {
                            lines.push((g.rect(&self.grid.rows, &self.grid.cols, [r, b[1], r, b[3]]), v));
                        }
                    }
                }
            } else if v.st.borders.iter().any(Option::is_some) {
                lines.push((rect, v.clone()));
            }
            if !v.text.is_empty() || v.icon.is_some() || v.rating.is_some() {
                texts.push((b, rect, v));
            }
        }

        // Long text can start outside the pane and run into it.
        for &r in rs {
            for (edge, dir) in [(c0, -1), (c1, 1)] {
                let mut c = edge;
                for _ in 0..24 {
                    if !self.doc.is_empty(s, r, c) {
                        break;
                    }
                    c += dir;
                    if !(1..=MAX_COL).contains(&c) {
                        break;
                    }
                }
                if c != edge && (1..=MAX_COL).contains(&c) && !self.doc.is_empty(s, r, c) {
                    let v = self.grid.cell(&self.doc, r, c);
                    if v.num.is_none() && !v.wrap && self.doc.ws(s).merged_cell_containing(r, c).is_none() {
                        texts.push(([r, c, r, c], g.rect(&self.grid.rows, &self.grid.cols, [r, c, r, c]), v));
                    }
                }
            }
        }

        let editing = self.edit.as_ref().filter(|e| e.sheet == s).map(|e| (e.row, e.col));
        for (b, rect, v) in &texts {
            if editing != Some((b[0], b[1])) {
                self.paint_text(&p, g, *b, *rect, v, pen);
            }
        }

        for (rect, v) in &lines {
            let [t, r, b, l] = &v.st.borders;
            let (l, r) = if g.rtl { (r, l) } else { (l, r) };
            let h = px / 2.0;
            let (x0, x1) = (rect.left() - if g.rtl { -h } else { h }, rect.right() - if g.rtl { -h } else { h });
            let (y0, y1) = (rect.top() - h, rect.bottom() - h);
            for (item, a, z) in [
                (t, pos2(x0, y0), pos2(x1, y0)),
                (b, pos2(x0, y1), pos2(x1, y1)),
                (l, pos2(x0, y0), pos2(x0, y1)),
                (r, pos2(x1, y0), pos2(x1, y1)),
            ] {
                if let Some((style, col)) = item {
                    border(&p, a, z, style, if pal.dark && v.st.fill.is_none() { edge_in_dark(*col, pal.cell) } else { *col }, px);
                }
            }
        }
    }

    fn paint_bar(&self, p: &egui::Painter, rect: Rect, b: &CfDataBar, t: &Theme, rtl: bool) {
        let r = rect.shrink2(vec2(2.0, 2.0));
        let axis = b.axis_position.clamp(0.0, 1.0) as f32;
        let v = b.value.clamp(-1.0, 1.0) as f32;
        let (from, to) = if v >= 0.0 { (axis, axis + (1.0 - axis) * v) } else { (axis + axis * v, axis) };
        let x = |f: f32| if rtl { r.right() - f * r.width() } else { r.left() + f * r.width() };
        let (a, z) = (x(from), x(to));
        let col = color(if v >= 0.0 { &b.positive_color } else { &b.negative_color }, t).unwrap_or(Color32::BLUE);
        let bar = Rect::from_min_max(pos2(a.min(z), r.top()), pos2(a.max(z), r.bottom()));
        if b.is_gradient && bar.width() > 1.0 {
            let (strong, soft) = (col.gamma_multiply(0.75), col.gamma_multiply(0.18));
            let flip = rtl ^ (v < 0.0);
            let c = if flip { [soft, strong] } else { [strong, soft] };
            p.add(Shape::gradient_rect(bar, egui::Direction::LeftToRight, c));
        } else {
            p.rect_filled(bar, 1.0, col.gamma_multiply(0.75));
        }
    }

    fn paint_text(&mut self, p: &egui::Painter, g: &Geo, b: [i32; 4], rect: Rect, v: &CView, pen: &Pen) {
        let s = self.doc.sheet();
        let st = v.st.clone();
        let pad = 3.0 * pen.z.max(0.6);
        let mut color = v.color.or(st.color);
        if color.is_none() && v.link {
            color = Some(pen.pal.accent);
        }
        let color = match (color, st.fill) {
            (Some(c), None) if pen.pal.dark => lift(c),
            (Some(c), _) => c,
            (None, Some(f)) => contrast(f),
            (None, None) => pen.pal.text,
        };
        self.fonts.want(pen.ctx, &v.text);
        let f = self.format(pen.ctx, &st, pen.z, color, v.link);
        let mut area = rect;

        // Headings leave room for their filter button.
        let filtered = self.doc.filters.get(&self.doc.ws(s).sheet_id).is_some_and(|f| b[0] == f.range[0] && (f.range[1]..=f.range[3]).contains(&b[1]));
        if filtered && area.width() > 40.0 {
            if g.rtl { area.min.x += 18.0 } else { area.max.x -= 18.0 }
        }

        let marks: Vec<(String, Color32)> = if let Some(i) = &v.icon {
            vec![(icon_glyph(&i.icon).into(), self::color(&i.color, &pen.theme).unwrap_or(color))]
        } else if let Some(r) = &v.rating {
            let on = self::color(&r.color, &pen.theme).unwrap_or(color);
            (0..r.max).map(|i| (icon_glyph(&r.icon).into(), if i < r.count { on } else { on.gamma_multiply(0.25) })).collect()
        } else {
            vec![]
        };
        for (glyph, col) in marks {
            let size = (rect.height() * 0.62).min(16.0 * pen.z);
            let x = if g.rtl { area.right() - pad - size / 2.0 } else { area.left() + pad + size / 2.0 };
            p.text(pos2(x, rect.center().y), egui::Align2::CENTER_CENTER, glyph, FontId::proportional(size), col);
            if g.rtl { area.max.x -= size + 1.0 } else { area.min.x += size + 1.0 }
        }
        if v.text.is_empty() {
            return;
        }

        let step = v.indent as f32 * 9.0 * pen.z;
        match v.align {
            Align::LEFT => area.min.x += step,
            Align::RIGHT => area.max.x -= step,
            _ => {}
        }
        let room = area.width() - 2.0 * pad;
        let wrap = v.wrap.then_some(room);
        let mut galley = self.layout(pen.ctx, &v.text, v.dir, &f, wrap, if v.wrap { v.align } else { Align::LEFT });
        let mut w = galley.size().x;
        let mut clip = area.shrink2(vec2(1.0, 0.0));
        if !v.wrap && w > room {
            if let Some(n) = v.num {
                // A number never spills: General rounds to fit, anything else shows ####.
                let mut fit = None;
                if st.num_fmt.eq_ignore_ascii_case("general") {
                    let int = format!("{:.0}", n.abs()).len();
                    for d in (0..=9usize.saturating_sub(int)).rev() {
                        let t = format!("{n:.d$}");
                        let g = self.layout(pen.ctx, &t, None, &f, None, Align::LEFT);
                        if g.size().x <= room {
                            fit = Some(g);
                            break;
                        }
                    }
                }
                galley = fit.unwrap_or_else(|| {
                    let one = self.layout(pen.ctx, "#", None, &f, None, Align::LEFT).size().x;
                    let n = ((room / one.max(1.0)).floor() as usize).max(1);
                    self.layout(pen.ctx, &"#".repeat(n), None, &f, None, Align::LEFT)
                });
                w = galley.size().x;
            } else if b[1] == b[3] && !matches!(st.h, H::Fill) {
                // Text spills over empty neighbours, on the side its alignment leaves open.
                let over = w - room;
                let (need_l, need_r) = match v.align {
                    Align::LEFT => (0.0, over),
                    Align::RIGHT => (over, 0.0),
                    _ => (over / 2.0, over / 2.0),
                };
                for (need, right) in [(need_l, false), (need_r, true)] {
                    let step = if right ^ g.rtl { 1 } else { -1 };
                    let (mut c, mut got) = (b[1] + step, 0.0);
                    while got < need && (1..=MAX_COL).contains(&c) && self.doc.is_empty(s, b[0], c)
                        && self.doc.ws(s).merged_cell_containing(b[0], c).is_none()
                    {
                        got += (self.grid.cols.size(c) * g.z) as f32;
                        c += step;
                    }
                    if got > 0.0 {
                        if right { clip.max.x += got } else { clip.min.x -= got }
                        // Hide the gridlines the text crosses.
                        if self.doc.ws(s).show_grid_lines && st.fill.is_none() {
                            let used = got.min(need + 2.0);
                            let (a, z) = if right { (rect.right() - 2.0, rect.right() + used) } else { (rect.left() - used, rect.left() + 2.0) };
                            let plain = {
                                let c = b[1] + step;
                                self.grid.cell(&self.doc, b[0], c).st.fill.is_none()
                            };
                            if plain {
                                p.rect_filled(Rect::from_min_max(pos2(a, rect.top() + 1.0), pos2(z, rect.bottom() - 2.0)), 0.0, pen.pal.cell);
                            }
                        }
                    }
                }
            }
        }
        let h = galley.size().y;
        let y = match st.v {
            V::Top | V::Justify | V::Distributed => area.top() + 1.0,
            V::Center => area.center().y - h / 2.0,
            V::Bottom => area.bottom() - h - 1.0,
        };
        // Overlong lines keep their first line visible.
        let y = if h > area.height() { area.top().max(y) } else { y };
        // A wrapped galley is positioned by its own alignment anchor.
        let x = match (v.align, v.wrap) {
            (Align::LEFT, _) => area.left() + pad,
            (Align::Center, true) => area.center().x,
            (Align::Center, false) => area.center().x - w / 2.0,
            (_, true) => area.right() - pad,
            (_, false) => area.right() - pad - w,
        };
        p.with_clip_rect(p.clip_rect().intersect(clip)).galley(pos2(x, y), galley, color);
    }
}

/// Dark colours chosen for white paper are brightened on the dark sheet.
fn lift(c: Color32) -> Color32 {
    let l = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    if l < 130.0 { c.lerp_to_gamma(Color32::WHITE, 0.62 * (1.0 - l / 200.0) + 0.12) } else { c }
}

/// Black rules turn light on the dark sheet and pale ones turn faint, keeping their weight.
fn edge_in_dark(c: Color32, cell: Color32) -> Color32 {
    let l = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    if l > 150.0 { c.lerp_to_gamma(cell, 0.7) } else { lift(c) }
}

fn border(p: &egui::Painter, a: Pos2, b: Pos2, s: &BorderStyle, c: Color32, px: f32) {
    let w = match s {
        BorderStyle::Thick => 3.0,
        BorderStyle::Medium | BorderStyle::MediumDashed | BorderStyle::MediumDashDot | BorderStyle::MediumDashDotDot => 2.0,
        _ => 1.0,
    };
    let st = Stroke::new((w * px).max(w * 0.8), c);
    match s {
        BorderStyle::Double => {
            let d = if a.y == b.y { vec2(0.0, 1.0) } else { vec2(1.0, 0.0) };
            p.line_segment([a - d, b - d], Stroke::new(px, c));
            p.line_segment([a + d, b + d], Stroke::new(px, c));
        }
        BorderStyle::Dotted => {
            p.extend(Shape::dashed_line(&[a, b], st, 1.5, 1.5));
        }
        BorderStyle::MediumDashed | BorderStyle::SlantDashDot | BorderStyle::MediumDashDot | BorderStyle::MediumDashDotDot => {
            p.extend(Shape::dashed_line(&[a, b], st, 6.0, 3.0));
        }
        _ => {
            p.line_segment([a, b], st);
        }
    }
}

// --------------------------------------------------------------- interaction

/// How far the sheet moves for each point the wheel or the touchpad reports. A notch of a
/// wheel is 60 of them (see `App::new`), so it moves the sheet by nine rows.
const SCROLL: f64 = 3.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    let t0 = std::time::Instant::now();
    app.grid.sync(&app.doc);
    let ctx = ui.ctx().clone();
    let pal = app.pal();
    let full = ui.available_rect_before_wrap();
    let id = ui.id().with("sheet");
    let resp = ui.interact(full, id, Sense::click_and_drag());
    let s = app.doc.sheet();
    let sheet_id = app.doc.ws(s).sheet_id;
    let rtl = app.doc.rtl.contains(&sheet_id);
    let z = app.zoom as f64;

    let mut view = app.view();
    let (fr, fc) = (app.doc.ws(s).frozen_rows, app.doc.ws(s).frozen_columns);
    let last_row = app.grid.rows.at(view.scroll[1] + app.grid.rows.start(fr + 1) + full.height() as f64 / z);
    let hw = (last_row.to_string().len().max(3) as f32 * 7.5 + 12.0).round();
    let (hh, bar) = (HEADER_H, BAR);
    let cells = if rtl {
        Rect::from_min_max(full.min + vec2(bar, hh), full.max - vec2(hw, bar))
    } else {
        Rect::from_min_max(full.min + vec2(hw, hh), full.max - vec2(bar, bar))
    };
    let fw = app.grid.cols.start(fc + 1) * z;
    let fh = app.grid.rows.start(fr + 1) * z;

    // Scrolling
    let (area_w, area_h) = ((cells.width() as f64 - fw).max(20.0) / z, (cells.height() as f64 - fh).max(20.0) / z);
    let (ox, oy) = (app.grid.cols.start(fc + 1), app.grid.rows.start(fr + 1));
    if resp.hovered() || resp.contains_pointer() {
        let (d, zoom) = ctx.input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
        if zoom != 1.0 {
            app.cmds.push(Cmd::Zoom(app.zoom * zoom));
        } else if d != Vec2::ZERO && app.dialog.is_none() && app.grid.filter.is_none() {
            view.scroll[0] -= if rtl { -d.x } else { d.x } as f64 / z * SCROLL;
            view.scroll[1] -= d.y as f64 / z * SCROLL;
        }
    }
    if let Some((r, c)) = app.grid.reveal.take() {
        if c > fc {
            let (a, b) = (app.grid.cols.start(c) - ox, app.grid.cols.start(c + 1) - ox);
            if b > view.scroll[0] + area_w {
                view.scroll[0] = b - area_w + 4.0;
            }
            if a < view.scroll[0] {
                view.scroll[0] = a;
            }
        }
        if r > fr {
            let (a, b) = (app.grid.rows.start(r) - oy, app.grid.rows.start(r + 1) - oy);
            if b > view.scroll[1] + area_h {
                view.scroll[1] = b - area_h + 4.0;
            }
            if a < view.scroll[1] {
                view.scroll[1] = a;
            }
        }
    }
    let end = [
        (app.grid.cols.start(MAX_COL + 1) - ox - area_w).max(0.0),
        (app.grid.rows.start(MAX_ROW + 1) - oy - area_h).max(0.0),
    ];
    for i in 0..2 {
        view.scroll[i] = view.scroll[i].clamp(0.0, end[i]);
    }
    let g = Geo { cells, z, fr, fc, fw, fh, scroll: view.scroll, rtl, ppp: ctx.pixels_per_point() };
    app.view_mut().scroll = view.scroll;
    app.grid.geo = Some(g);

    pointer(app, ui, &resp, &g, full, hw, area_w, area_h, [ox, oy]);
    if app.grid.focus && app.edit.is_none() && app.dialog.is_none() {
        keyboard(app, ui, id);
    }

    // Painting: frozen panes last so they sit on top.
    let p = ui.painter().with_clip_rect(full);
    let pen = Pen { ctx: &ctx, pal, theme: app.doc.m.get_theme(), z: z as f32 };
    let split_x = (fw as f32).min(cells.width());
    let split_y = (fh as f32).min(cells.height());
    let xr = |a: f32, b: f32| if rtl { (cells.right() - b, cells.right() - a) } else { (cells.left() + a, cells.left() + b) };
    let cols_f = app.grid.cols.visible(0.0, fw / z, fc);
    let rows_f = app.grid.rows.visible(0.0, fh / z, fr);
    let cols_s = app.grid.cols.visible(ox + view.scroll[0], ox + view.scroll[0] + area_w, MAX_COL);
    let rows_s = app.grid.rows.visible(oy + view.scroll[1], oy + view.scroll[1] + area_h, MAX_ROW);
    let mut panes = vec![];
    for (rs, y0, y1, frozen_r) in [(&rows_s, split_y, cells.height(), false), (&rows_f, 0.0, split_y, true)] {
        for (cs, x0, x1, frozen_c) in [(&cols_s, split_x, cells.width(), false), (&cols_f, 0.0, split_x, true)] {
            if x1 > x0 && y1 > y0 {
                let (a, b) = xr(x0, x1);
                let clip = Rect::from_min_max(pos2(a, cells.top() + y0), pos2(b, cells.top() + y1));
                panes.push((clip, frozen_r, frozen_c));
                app.paint_pane(&p, &g, clip, rs, cs, &pen);
            }
        }
    }
    overlays(app, &p, &g, &panes, &pal, &ctx);
    if fc > 0 {
        let x = if rtl { cells.right() - split_x } else { cells.left() + split_x };
        p.vline(x, cells.y_range(), Stroke::new(1.0, pal.weak.gamma_multiply(0.7)));
    }
    if fr > 0 {
        p.hline(cells.x_range(), cells.top() + split_y, Stroke::new(1.0, pal.weak.gamma_multiply(0.7)));
    }
    let all_cols: Vec<i32> = cols_s.iter().chain(&cols_f).copied().collect();
    let all_rows: Vec<i32> = rows_s.iter().chain(&rows_f).copied().collect();
    headers(app, &p, &g, full, hw, &all_rows, &all_cols, split_x, split_y, &pal);
    scrollbars(app, &p, &g, full, area_w, area_h, [ox, oy], &pal, resp.hover_pos());

    resp.context_menu(|ui| context_menu(app, ui));
    crate::edit::cell_editor(app, ui, &g);
    crate::dialogs::filter_popup(app, &ctx);
    if app.busy() {
        p.rect_filled(full, 0.0, pal.cell.gamma_multiply(0.8));
        ui.put(Rect::from_center_size(full.center(), vec2(40.0, 40.0)), egui::Spinner::new().size(32.0).color(pal.accent));
        p.text(full.center() + vec2(0.0, 36.0), egui::Align2::CENTER_CENTER, "Opening…", FontId::proportional(14.0), pal.weak);
    }
    app.grid.last_ms = t0.elapsed().as_secs_f64() * 1000.0;
}

pub const REF_COLORS: [Color32; 6] = [
    Color32::from_rgb(0x2F, 0x6F, 0xDE),
    Color32::from_rgb(0xC2, 0x41, 0x6B),
    Color32::from_rgb(0x8A, 0x4F, 0xC9),
    Color32::from_rgb(0xD0, 0x7A, 0x12),
    Color32::from_rgb(0x12, 0x8E, 0x9C),
    Color32::from_rgb(0x5E, 0x8C, 0x1F),
];

fn overlays(app: &mut App, p: &egui::Painter, g: &Geo, panes: &[(Rect, bool, bool)], pal: &Pal, ctx: &Context) {
    let s = app.doc.sheet();
    let sel = app.sel();
    let v = app.view();
    let active = {
        let m = app.doc.ws(s).merged_cell_containing(v.active.0, v.active.1);
        m.map_or([v.active.0, v.active.1, v.active.0, v.active.1], |m| [m.row, m.column, m.last_row(), m.last_column()])
    };
    let to_rect = |app: &App, r: [i32; 4]| g.rect(&app.grid.rows, &app.grid.cols, r);
    let refs: Vec<([i32; 4], Color32)> = app.edit.as_ref().map(|e| e.ref_boxes(&app.doc, s)).unwrap_or_default();
    let ants = app.clip.as_ref().filter(|c| c.sheet_id == app.doc.ws(s).sheet_id).map(|c| c.range);
    let filter = app.doc.filters.get(&app.doc.ws(s).sheet_id).cloned();
    let found: Vec<(i32, i32)> = app.find.as_ref().map(|f| f.hits.iter().filter(|h| h.0 == s).map(|h| (h.1, h.2)).collect()).unwrap_or_default();

    for (clip, frozen_r, frozen_c) in panes {
        let p = p.with_clip_rect(*clip);
        // A range that spans the freeze line is drawn by each pane from its own side.
        let part = |app: &App, r: [i32; 4]| -> Option<Rect> {
            let (mut a, mut b) = (r, r);
            if *frozen_r { b[2] = b[2].min(g.fr) } else { a[0] = a[0].max(g.fr + 1) }
            if *frozen_c { b[3] = b[3].min(g.fc) } else { a[1] = a[1].max(g.fc + 1) }
            let q = [a[0], a[1], b[2], b[3]];
            (q[0] <= q[2] && q[1] <= q[3]).then(|| to_rect(app, q))
        };
        if let Some(f) = &filter {
            for c in f.range[1]..=f.range[3] {
                let Some(r) = part(app, [f.range[0], c, f.range[0], c]) else { continue };
                if r.intersects(*clip) {
                    let b = filter_button(r, g.rtl);
                    let on = f.allowed.contains_key(&(c - f.range[1]));
                    p.rect(b, 4.0, if on { pal.accent } else { pal.surface }, Stroke::new(1.0, pal.line), StrokeKind::Inside);
                    let (glyph, col) = if on { (ph::FUNNEL, pal.surface) } else { (ph::CARET_DOWN, pal.weak) };
                    p.text(b.center(), egui::Align2::CENTER_CENTER, glyph, FontId::proportional(b.height() * 0.68), col);
                }
            }
        }
        for h in &found {
            if let Some(r) = part(app, [h.0, h.1, h.0, h.1]).filter(|r| r.intersects(*clip)) {
                p.rect_filled(r, 0.0, Color32::from_rgb(0xFF, 0xC8, 0x3D).gamma_multiply(0.28));
            }
        }
        for (r, c) in &refs {
            if let Some(r) = part(app, *r) {
                p.rect(r.shrink(1.0), 0.0, c.gamma_multiply(0.10), Stroke::new(1.6, *c), StrokeKind::Middle);
            }
        }
        if app.edit.as_ref().is_some_and(|e| e.is_formula()) {
            continue;
        }
        if let Some(r) = part(app, sel) {
            if sel != active {
                // Tint everything but the active cell.
                let tint = pal.accent.gamma_multiply(if pal.dark { 0.20 } else { 0.11 });
                let r = r.intersect(*clip);
                match part(app, active) {
                    Some(a) => {
                        let a = a.intersect(r);
                        for q in [
                            Rect::from_min_max(r.min, pos2(r.right(), a.top())),
                            Rect::from_min_max(pos2(r.left(), a.bottom()), r.max),
                            Rect::from_min_max(pos2(r.left(), a.top()), pos2(a.left(), a.bottom())),
                            Rect::from_min_max(pos2(a.right(), a.top()), pos2(r.right(), a.bottom())),
                        ] {
                            if q.is_positive() {
                                p.rect_filled(q, 0.0, tint);
                            }
                        }
                    }
                    None => {
                        p.rect_filled(r, 0.0, tint);
                    }
                }
            }
        }
        let outline = to_rect(app, sel);
        p.rect_stroke(outline, 0.0, Stroke::new(2.0, pal.accent), StrokeKind::Middle);
        if app.edit.is_none() {
            let h = handle(outline, g.rtl);
            p.rect(h, 1.5, pal.accent, Stroke::new(1.0, pal.cell), StrokeKind::Outside);
        }
        for target in [app.grid.fill_to, app.grid.move_to].into_iter().flatten() {
            let r = to_rect(app, target);
            p.extend(Shape::dashed_line(&[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()], Stroke::new(1.5, pal.accent), 5.0, 3.0));
        }
        if let Some(r) = ants {
            let r = to_rect(app, r).intersect(clip.expand(10.0)).shrink(1.0);
            let shift = (ctx.input(|i| i.time) * 16.0).rem_euclid(9.0) as f32;
            for (a, b) in [(r.left_top(), r.right_top()), (r.right_top(), r.right_bottom()), (r.right_bottom(), r.left_bottom()), (r.left_bottom(), r.left_top())] {
                p.extend(Shape::dashed_line_with_offset(&[a, b], Stroke::new(1.5, pal.accent), &[5.0], &[4.0], shift - 9.0));
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
    }
}

fn handle(sel: Rect, rtl: bool) -> Rect {
    let c = if rtl { sel.left_bottom() } else { sel.right_bottom() };
    Rect::from_center_size(c, Vec2::splat(7.0))
}

fn filter_button(r: Rect, rtl: bool) -> Rect {
    let s = (r.height() - 4.0).clamp(8.0, 17.0);
    let x = if rtl { r.left() + 2.0 + s / 2.0 } else { r.right() - 3.0 - s / 2.0 };
    Rect::from_center_size(pos2(x, r.bottom() - 2.0 - s / 2.0), Vec2::splat(s))
}

#[allow(clippy::too_many_arguments)]
fn headers(app: &mut App, p: &egui::Painter, g: &Geo, full: Rect, hw: f32, rows: &[i32], cols: &[i32], sx: f32, sy: f32, pal: &Pal) {
    let hh = HEADER_H;
    let sel = app.sel();
    let font = FontId::proportional(11.5);
    let bold = FontId::new(11.5, crate::theme::semibold());
    let top = Rect::from_min_max(full.min, pos2(full.right(), full.top() + hh));
    let side = if g.rtl {
        Rect::from_min_max(pos2(full.right() - hw, full.top() + hh), full.max)
    } else {
        Rect::from_min_max(pos2(full.left(), full.top() + hh), pos2(full.left() + hw, full.bottom()))
    };
    p.rect_filled(top, 0.0, pal.header);
    p.rect_filled(side, 0.0, pal.header);
    let line = Stroke::new(1.0, pal.line);

    for &c in cols {
        let r = g.rect(&app.grid.rows, &app.grid.cols, [1, c, 1, c]);
        let clip = if c > g.fc {
            if g.rtl { Rect::from_min_max(pos2(g.cells.left(), top.top()), pos2(g.cells.right() - sx, top.bottom())) } else { Rect::from_min_max(pos2(g.cells.left() + sx, top.top()), pos2(g.cells.right(), top.bottom())) }
        } else {
            Rect::from_x_y_ranges(g.cells.x_range(), top.y_range())
        };
        let q = p.with_clip_rect(clip);
        let r = Rect::from_x_y_ranges(r.x_range(), top.y_range());
        let on = (sel[1]..=sel[3]).contains(&c);
        let all = on && sel[0] == 1 && sel[2] == MAX_ROW;
        if on {
            q.rect_filled(r, 0.0, if all { pal.accent } else { pal.accent_soft });
        }
        let col = if all { pal.surface } else if on { pal.accent } else { pal.weak };
        q.text(r.center(), egui::Align2::CENTER_CENTER, col_name(c), if on { bold.clone() } else { font.clone() }, col);
        q.vline(if g.rtl { r.left() + 0.5 } else { r.right() - 0.5 }, r.y_range().shrink(5.0), line);
    }
    for &r1 in rows {
        let r = g.rect(&app.grid.rows, &app.grid.cols, [r1, 1, r1, 1]);
        let clip = if r1 > g.fr { Rect::from_min_max(pos2(side.left(), g.cells.top() + sy), pos2(side.right(), g.cells.bottom())) } else { Rect::from_x_y_ranges(side.x_range(), g.cells.y_range()) };
        let q = p.with_clip_rect(clip);
        let r = Rect::from_x_y_ranges(side.x_range(), r.y_range());
        let on = (sel[0]..=sel[2]).contains(&r1);
        let all = on && sel[1] == 1 && sel[3] == MAX_COL;
        if on {
            q.rect_filled(r, 0.0, if all { pal.accent } else { pal.accent_soft });
        }
        let col = if all { pal.surface } else if on { pal.accent } else { pal.weak };
        q.text(r.center(), egui::Align2::CENTER_CENTER, r1.to_string(), if on { bold.clone() } else { font.clone() }, col);
        if r.height() > 6.0 {
            q.hline(r.x_range().shrink(6.0), r.bottom() - 0.5, line);
        }
    }
    p.hline(full.x_range(), top.bottom() - 0.5, line);
    p.vline(if g.rtl { side.left() + 0.5 } else { side.right() - 0.5 }, full.y_range(), line);
    // Select-all corner
    let corner = Rect::from_x_y_ranges(side.x_range(), top.y_range());
    p.rect_filled(corner.shrink(0.5), 0.0, pal.header);
    let c = corner.shrink(5.0);
    let tri = if g.rtl { vec![c.left_bottom(), c.right_bottom(), c.left_bottom() - vec2(0.0, 9.0)] } else { vec![c.right_bottom(), c.left_bottom() + vec2(c.width() - 9.0, 0.0), c.right_bottom() - vec2(0.0, 9.0)] };
    let tri = if g.rtl { vec![tri[0], tri[0] + vec2(9.0, 0.0), tri[2]] } else { tri };
    p.add(Shape::convex_polygon(tri, pal.weak.gamma_multiply(0.5), Stroke::NONE));
}

/// Track and thumb rectangles: `[horizontal, vertical]`.
fn bars(app: &App, g: &Geo, full: Rect, aw: f64, ah: f64, o: [f64; 2]) -> [(Rect, Rect, f64); 2] {
    let u = app.grid.used;
    // Room to travel: the used range plus a screenful, or wherever the user has gone.
    let len = [
        (app.grid.cols.start(u[3] + 1) - o[0] + aw).max(g.scroll[0] + aw * 1.5),
        (app.grid.rows.start(u[2] + 1) - o[1] + ah).max(g.scroll[1] + ah * 1.5),
    ];
    let h = Rect::from_min_max(pos2(g.cells.left(), full.bottom() - BAR), pos2(g.cells.right(), full.bottom()));
    let x = if g.rtl { full.left() } else { full.right() - BAR };
    let v = Rect::from_min_max(pos2(x, g.cells.top()), pos2(x + BAR, g.cells.bottom()));
    let thumb = |t: (f32, f32), pos: f64, page: f64, len: f64| {
        let l = t.1 - t.0;
        let size = ((page / len) as f32 * l).max(28.0);
        let k = (pos / (len - page).max(1.0)) as f32;
        (t.0 + (l - size) * k.min(1.0), size, (len - page) / (l - size).max(1.0) as f64)
    };
    let (a, sz, kx) = thumb((h.left(), h.right()), g.scroll[0], aw, len[0]);
    let a = if g.rtl { h.left() + h.right() - a - sz } else { a };
    let hx = Rect::from_min_size(pos2(a, h.top() + 2.5), vec2(sz, BAR - 5.0));
    let (b, sz, ky) = thumb((v.top(), v.bottom()), g.scroll[1], ah, len[1]);
    let vy = Rect::from_min_size(pos2(v.left() + 2.5, b), vec2(BAR - 5.0, sz));
    [(h, hx, kx), (v, vy, ky)]
}

#[allow(clippy::too_many_arguments)]
fn scrollbars(app: &App, p: &egui::Painter, g: &Geo, full: Rect, aw: f64, ah: f64, o: [f64; 2], pal: &Pal, hover: Option<Pos2>) {
    let b = bars(app, g, full, aw, ah, o);
    for (i, (track, thumb, _)) in b.iter().enumerate() {
        p.rect_filled(*track, 0.0, pal.header);
        let active = matches!((i, app.grid.drag), (0, Drag::BarX(_)) | (1, Drag::BarY(_)));
        let hot = active || hover.is_some_and(|h| track.contains(h));
        p.rect_filled(*thumb, 4.0, pal.weak.gamma_multiply(if hot { 0.75 } else { 0.38 }));
    }
    p.rect_filled(Rect::from_min_max(pos2(b[1].0.left(), b[0].0.top()), pos2(b[1].0.right(), full.bottom())), 0.0, pal.header);
}

#[allow(clippy::too_many_arguments)]
fn pointer(app: &mut App, ui: &mut Ui, resp: &egui::Response, g: &Geo, full: Rect, hw: f32, aw: f64, ah: f64, o: [f64; 2]) {
    let ctx = ui.ctx().clone();
    let (pos, press, down, released, second, now, mods) = ctx.input(|i| {
        (
            i.pointer.interact_pos().or(i.pointer.hover_pos()),
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.primary_released(),
            i.pointer.secondary_pressed(),
            i.time,
            i.modifiers,
        )
    });
    let Some(pos) = pos else { return };
    // egui reports a double click when the button comes up again; here it counts going down.
    let mut double = false;
    if press {
        let (t, p) = app.grid.last_press;
        double = now - t <= ctx.options(|o| o.input_options.max_double_click_delay) && p.distance(pos) < 6.0;
        app.grid.last_press = if double { (f64::NEG_INFINITY, pos) } else { (now, pos) };
    }
    let blocked = app.dialog.is_some() || app.busy();
    let over = resp.contains_pointer() && !blocked && !egui::Popup::is_any_open(&ctx);
    let s = app.doc.sheet();
    let in_top = pos.y < full.top() + HEADER_H;
    let in_side = if g.rtl { pos.x > full.right() - hw } else { pos.x < full.left() + hw };
    let (r, c) = (g.hit_row(&app.grid.rows, pos.y), g.hit_col(&app.grid.cols, pos.x));
    let sel = app.sel();

    // The column or row whose trailing edge is under the pointer.
    let near = 4.5;
    let edge_col = |app: &App| {
        [c, app.grid.cols.step(c, -1)].into_iter().find(|&k| {
            let q = g.rect(&app.grid.rows, &app.grid.cols, [1, k, 1, k]);
            (if g.rtl { q.left() } else { q.right() } - pos.x).abs() < near
        })
    };
    let edge_row = |app: &App| {
        [r, app.grid.rows.step(r, -1)].into_iter().find(|&k| {
            (g.rect(&app.grid.rows, &app.grid.cols, [k, 1, k, 1]).bottom() - pos.y).abs() < near
        })
    };
    let outline = g.rect(&app.grid.rows, &app.grid.cols, sel);
    let on_handle = app.edit.is_none() && handle(outline, g.rtl).expand(2.0).contains(pos) && g.cells.contains(pos);
    let on_border = app.edit.is_none() && g.cells.contains(pos) && outline.expand(2.5).contains(pos) && !outline.shrink(2.5).contains(pos);
    let filter_hit = app.doc.filters.get(&app.doc.ws(s).sheet_id).filter(|f| r == f.range[0] && (f.range[1]..=f.range[3]).contains(&c)).and_then(|f| {
        let b = filter_button(g.rect(&app.grid.rows, &app.grid.cols, [r, c, r, c]), g.rtl);
        (b.contains(pos) && g.cells.contains(pos)).then_some((c - f.range[1], b))
    });
    let b = bars(app, g, full, aw, ah, o);

    if over && app.grid.drag == Drag::None {
        let link = mods.command && g.cells.contains(pos) && app.doc.ws(s).links.contains_key(&(r, c));
        ctx.set_cursor_icon(if b.iter().any(|x| x.0.contains(pos)) {
            CursorIcon::Default
        } else if in_top && in_side {
            CursorIcon::Default
        } else if in_top {
            if edge_col(app).is_some() { CursorIcon::ResizeHorizontal } else { CursorIcon::Default }
        } else if in_side {
            if edge_row(app).is_some() { CursorIcon::ResizeVertical } else { CursorIcon::Default }
        } else if filter_hit.is_some() || link {
            CursorIcon::PointingHand
        } else if on_handle {
            CursorIcon::Crosshair
        } else if on_border {
            CursorIcon::Move
        } else if app.painter.is_some() {
            CursorIcon::Copy
        } else {
            CursorIcon::Cell
        });
    }

    if over && press {
        app.name_box = None;
        if app.renaming.is_some() {
            app.renaming = None;
        }
        for (i, (track, thumb, k)) in b.iter().enumerate() {
            if track.contains(pos) {
                let (at, start, size) = if i == 0 { (pos.x, thumb.left(), thumb.width()) } else { (pos.y, thumb.top(), thumb.height()) };
                let grab = if thumb.contains(pos) { at - start } else { size / 2.0 };
                let _ = k;
                app.grid.drag = if i == 0 { Drag::BarX(grab) } else { Drag::BarY(grab) };
            }
        }
        if matches!(app.grid.drag, Drag::BarX(_) | Drag::BarY(_)) {
            // handled below
        } else if in_top && in_side {
            if app.finish_edit(&ctx) {
                app.select([1, 1, MAX_ROW, MAX_COL]);
            }
        } else if in_top && edge_col(app).is_some() && !double {
            let k = edge_col(app).unwrap();
            app.grid.drag = Drag::SizeCol(k, app.grid.cols.size(k), pos.x);
        } else if in_side && edge_row(app).is_some() && !double {
            let k = edge_row(app).unwrap();
            app.grid.drag = Drag::SizeRow(k, app.grid.rows.size(k), pos.y);
        } else if in_top && double && (edge_col(app).is_some() || !app.can_point()) {
            let k = edge_col(app).unwrap_or(c);
            app.grid.drag = Drag::None;
            let (a, z) = if (sel[1]..=sel[3]).contains(&k) && sel[2] == MAX_ROW { (sel[1], sel[3]) } else { (k, k) };
            let r = app.autofit_cols(&ctx, a, z);
            app.check(r);
        } else if in_side && double && (edge_row(app).is_some() || !app.can_point()) {
            let k = edge_row(app).unwrap_or(r);
            let (a, z) = if (sel[0]..=sel[2]).contains(&k) && sel[3] == MAX_COL { (sel[0], sel[2]) } else { (k, k) };
            let r = app.autofit_rows(&ctx, a, z);
            app.check(r);
        } else if app.can_point() && !in_top && !in_side {
            app.point_at((r, c), mods.shift);
            app.grid.drag = Drag::Point;
        } else if app.can_point() && (in_top || in_side) {
            let whole = if in_top { [1, c, MAX_ROW, c] } else { [r, 1, r, MAX_COL] };
            app.point_range(whole);
        } else if in_top || in_side {
            if app.finish_edit(&ctx) {
                let v = app.view_mut();
                if in_top {
                    if !mods.shift {
                        v.anchor = (1, c);
                        v.active = (1, c);
                    }
                    v.anchor.0 = 1;
                    v.head = (MAX_ROW, c);
                    app.grid.drag = Drag::Cols;
                } else {
                    if !mods.shift {
                        v.anchor = (r, 1);
                        v.active = (r, 1);
                    }
                    v.anchor.1 = 1;
                    v.head = (r, MAX_COL);
                    app.grid.drag = Drag::Rows;
                }
            }
        } else if let Some((col, b)) = filter_hit {
            if app.finish_edit(&ctx) {
                crate::dialogs::open_filter(app, col, b.left_bottom() + vec2(0.0, 3.0));
            }
        } else if on_handle && double {
            // Fill down as far as the neighbouring column has data.
            let near = [sel[1] - 1, sel[3] + 1].into_iter().filter(|c| (1..=MAX_COL).contains(c));
            let end = near.map(|c| {
                let mut r = sel[2];
                while !app.doc.is_empty(s, r + 1, c) && r < MAX_ROW - 1 {
                    r += 1;
                }
                r
            });
            let end = end.max().unwrap_or(sel[2]);
            if end > sel[2] {
                app.do_fill(sel, [sel[0], sel[1], end, sel[3]], mods.command);
            } else {
                app.say("There is no data beside these cells to fill down to");
            }
            app.grid.drag = Drag::None;
        } else if on_handle {
            app.grid.drag = Drag::Fill;
        } else if on_border && !double && !mods.shift {
            app.grid.drag = Drag::Move(r.clamp(sel[0], sel[2]) - sel[0], c.clamp(sel[1], sel[3]) - sel[1]);
        } else if app.finish_edit(&ctx) {
            if double {
                app.start_edit(None, false);
            } else if mods.command && app.doc.ws(s).links.contains_key(&(r, c)) {
                app.select_cell(r, c);
                app.cmds.push(Cmd::OpenLink);
            } else if mods.shift {
                app.view_mut().head = (r, c);
                app.grid.drag = Drag::Cells;
            } else {
                let (r, c) = app.doc.ws(s).merge_anchor(r, c);
                app.select([r, c, r, c]);
                app.grid.drag = Drag::Cells;
            }
        }
    }

    if over && second && app.finish_edit(&ctx) {
        let (on, hit) = if in_top && !in_side {
            (On::Cols, [1, c, MAX_ROW, c])
        } else if in_side && !in_top {
            (On::Rows, [r, 1, r, MAX_COL])
        } else {
            (On::Cells, [r, c, r, c])
        };
        app.grid.menu_on = on;
        let inside = sel[0] <= hit[0] && sel[1] <= hit[1] && sel[2] >= hit[2] && sel[3] >= hit[3];
        if !inside {
            app.select(hit);
        }
    }

    if down && app.grid.drag != Drag::None {
        // Keep scrolling while dragging past an edge.
        let scrolls = matches!(app.grid.drag, Drag::Cells | Drag::Cols | Drag::Rows | Drag::Fill | Drag::Point | Drag::Move(..));
        if scrolls && !g.cells.contains(pos) && !press {
            let past = |v: f32, a: f32, b: f32| if v < a { v - a } else if v > b { v - b } else { 0.0 };
            let dx = past(pos.x, g.cells.left(), g.cells.right());
            let dy = past(pos.y, g.cells.top(), g.cells.bottom());
            if app_drag_axis(app.grid.drag).0 {
                app.view_mut().scroll[0] += (if g.rtl { -dx } else { dx } as f64 * 0.35).clamp(-60.0, 60.0);
            }
            if app_drag_axis(app.grid.drag).1 {
                app.view_mut().scroll[1] += (dy as f64 * 0.35).clamp(-60.0, 60.0);
            }
            ctx.request_repaint();
        }
        let inside = pos2(pos.x.clamp(g.cells.left() + 1.0, g.cells.right() - 1.0), pos.y.clamp(g.cells.top() + 1.0, g.cells.bottom() - 1.0));
        let (r, c) = (g.hit_row(&app.grid.rows, inside.y), g.hit_col(&app.grid.cols, inside.x));
        match app.grid.drag {
            Drag::Cells => app.view_mut().head = (r, c),
            Drag::Cols => app.view_mut().head = (MAX_ROW, c),
            Drag::Rows => app.view_mut().head = (r, MAX_COL),
            Drag::Point if !press => app.point_at((r, c), true),
            Drag::SizeCol(k, start, x) => {
                let d = if g.rtl { x - pos.x } else { pos.x - x };
                let w = (start + d as f64 / g.z).clamp(0.0, 1790.0);
                preview_size(&mut app.grid.cols, k, w);
                egui::Tooltip::always_open(ctx.clone(), resp.layer_id, resp.id.with("size"), egui::PopupAnchor::Pointer).show(|ui| ui.label(format!("Width: {:.2} ({} px)", w / 7.0, w.round())));
            }
            Drag::SizeRow(k, start, y) => {
                let h = (start + (pos.y - y) as f64 / g.z).clamp(0.0, 545.0);
                preview_size(&mut app.grid.rows, k, h);
                egui::Tooltip::always_open(ctx.clone(), resp.layer_id, resp.id.with("size"), egui::PopupAnchor::Pointer).show(|ui| ui.label(format!("Height: {:.2} ({} px)", h * 0.75, h.round())));
            }
            Drag::Fill => {
                let (dr, dc) = ((r - sel[2]).max(sel[0] - r).max(0), (c - sel[3]).max(sel[1] - c).max(0));
                app.grid.fill_to = if on_handle || (dr == 0 && dc == 0) {
                    None
                } else if dr >= dc {
                    Some([sel[0].min(r), sel[1], sel[2].max(r), sel[3]])
                } else {
                    Some([sel[0], sel[1].min(c), sel[2], sel[3].max(c)])
                };
            }
            Drag::Move(dr, dc) => {
                let (h, w) = (sel[2] - sel[0], sel[3] - sel[1]);
                let r0 = if h == MAX_ROW - 1 { 1 } else { (r - dr).clamp(1, MAX_ROW - h) };
                let c0 = if w == MAX_COL - 1 { 1 } else { (c - dc).clamp(1, MAX_COL - w) };
                let to = [r0, c0, r0 + h, c0 + w];
                app.grid.move_to = (to != sel).then_some(to);
            }
            Drag::BarX(grab) => {
                let (track, thumb, k) = b[0];
                let x = if g.rtl { track.right() - (pos.x - grab + thumb.width()) } else { pos.x - grab - track.left() };
                app.view_mut().scroll[0] = (x as f64 * k).max(0.0);
            }
            Drag::BarY(grab) => {
                let (track, _, k) = b[1];
                app.view_mut().scroll[1] = ((pos.y - grab - track.top()) as f64 * k).max(0.0);
            }
            Drag::None | Drag::Point => {}
        }
        if app.grid.drag != Drag::None && !press {
            ctx.request_repaint();
        }
    }

    if released {
        let drag = std::mem::replace(&mut app.grid.drag, Drag::None);
        match drag {
            Drag::SizeCol(k, start, _) => {
                let w = app.grid.cols.size(k);
                if (w - start).abs() > 0.5 {
                    // A drag on one of several selected columns resizes them all.
                    let (a, z) = if (sel[1]..=sel[3]).contains(&k) && sel[2] == MAX_ROW { (sel[1], sel[3]) } else { (k, k) };
                    let r = app.doc.tx(|t| t.style(|m| m.set_columns_width(s, a, z, w / COL_PX)));
                    app.check(r);
                }
                app.grid.clear();
            }
            Drag::SizeRow(k, start, _) => {
                let h = app.grid.rows.size(k);
                if (h - start).abs() > 0.5 {
                    let (a, z) = if (sel[0]..=sel[2]).contains(&k) && sel[3] == MAX_COL { (sel[0], sel[2].min(app.doc.used(s)[2].max(k))) } else { (k, k) };
                    let r = app.doc.tx(|t| t.style(|m| m.set_rows_height(s, a, z, h / ROW_PX)));
                    app.check(r);
                }
                app.grid.clear();
            }
            Drag::Fill => {
                if let Some(to) = app.grid.fill_to.take() {
                    app.do_fill(sel, to, mods.command);
                }
            }
            Drag::Move(..) => {
                if let Some(to) = app.grid.move_to.take() {
                    let copy = mods.command;
                    let clip = app.doc.copy(s, sel, !copy);
                    match app.doc.paste(&clip, s, [to[0], to[1], to[0], to[1]], PasteKind::All) {
                        Ok(_) => app.select(to),
                        Err(e) => app.check(Err(e)),
                    }
                } else {
                    app.select_cell(r, c);
                }
            }
            Drag::Cells => {
                if let Some(clip) = app.painter.take() {
                    let to = app.sel();
                    match app.doc.paste(&clip, s, to, PasteKind::Formats) {
                        Ok(r) => app.select(r),
                        Err(e) => app.check(Err(e)),
                    }
                }
            }
            _ => {}
        }
    }
}

fn app_drag_axis(d: Drag) -> (bool, bool) {
    (d != Drag::Rows, d != Drag::Cols)
}

fn preview_size(a: &mut Axis, i: i32, size: f64) {
    let mut v: Vec<(i32, f64)> = a.ex.iter().map(|x| (x.0, x.1)).filter(|x| x.0 != i).collect();
    v.push((i, size));
    *a = Axis::new(a.default, a.max, v);
}

impl App {
    /// The fill handle. Series continue; Ctrl switches between copying and counting.
    pub fn do_fill(&mut self, src: [i32; 4], to: [i32; 4], ctrl: bool) {
        let s = self.doc.sheet();
        let one = src[0] == src[2] && src[1] == src[3];
        let number = one && self.doc.kind(s, src[0], src[1]) == CellType::Number && !self.doc.is_empty(s, src[0], src[1])
            && !self.doc.content(s, src[0], src[1]).starts_with('=');
        let date = number && self.doc.style_of(s, src[0], src[1]).num_fmt.contains(['y', 'd']);
        let shrunk = to[0] >= src[0] && to[1] >= src[1] && to[2] <= src[2] && to[3] <= src[3];
        let r = if shrunk {
            Ok(())
        } else if number && (ctrl != date) && to[0] == src[0] && to[1] == src[1] {
            self.doc.series(s, to, crate::doc::Series::Linear, 1.0, None)
        } else if one && (number || ctrl) {
            match (to[2] > src[2], to[0] < src[0], to[3] > src[3]) {
                (true, _, _) => self.doc.fill(s, to, true),
                (_, true, _) => self.doc.fill_back(s, to, true),
                (_, _, true) => self.doc.fill(s, to, false),
                _ => self.doc.fill_back(s, to, false),
            }
        } else {
            self.doc.autofill(s, src, to)
        };
        self.check(r);
        self.select(to);
    }

    pub fn paste_event(&mut self, text: &str) {
        let s = self.doc.sheet();
        let sel = self.sel();
        let kind = std::mem::replace(&mut self.paste_kind, PasteKind::All);
        let norm = |t: &str| t.replace('\r', "").trim_end().to_string();
        let ours = self.clip.clone().filter(|c| norm(&c.text) == norm(text));
        let r = match ours {
            Some(c) => {
                let r = self.doc.paste(&c, s, sel, kind);
                if c.cut && r.is_ok() {
                    self.clip = None;
                }
                r
            }
            None if kind == PasteKind::Formats => Err("Copy some cells first".into()),
            None => {
                self.clip = None;
                self.doc.paste_text(s, sel[0], sel[1], text)
            }
        };
        match r {
            Ok(r) => self.select(r),
            Err(e) => self.check(Err(e)),
        }
    }

    /// Ctrl+arrow: to the edge of the current block of data, or to the next block.
    fn edge(&self, (r, c): (i32, i32), (dr, dc): (i32, i32)) -> (i32, i32) {
        let s = self.doc.sheet();
        let u = self.doc.used(s);
        let ok = |r: i32, c: i32| (1..=MAX_ROW).contains(&r) && (1..=MAX_COL).contains(&c);
        let has = |r: i32, c: i32| ok(r, c) && !self.doc.is_empty(s, r, c);
        let limit = (
            if dr > 0 { MAX_ROW } else if dr < 0 { 1 } else { r },
            if dc > 0 { MAX_COL } else if dc < 0 { 1 } else { c },
        );
        let (mut r, mut c) = (r, c);
        if has(r, c) && has(r + dr, c + dc) {
            while has(r + dr, c + dc) {
                r += dr;
                c += dc;
            }
            return (r, c);
        }
        loop {
            r += dr;
            c += dc;
            if !ok(r, c) || (dr > 0 && r > u[2]) || (dc > 0 && c > u[3]) {
                return limit;
            }
            if has(r, c) {
                return (r, c);
            }
        }
    }
}

fn keyboard(app: &mut App, ui: &mut Ui, id: egui::Id) {
    let ctx = ui.ctx().clone();
    let other = ctx.memory(|m| m.focused().is_some_and(|f| f != id));
    if other || app.renaming.is_some() || app.name_box.is_some() || egui::Popup::is_any_open(&ctx) || app.grid.filter.is_some() {
        return;
    }
    // Keep Tab, arrows and Escape for the sheet.
    ctx.memory_mut(|m| {
        if !m.has_focus(id) {
            m.request_focus(id);
        }
        m.set_focus_lock_filter(id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true });
    });
    let (events, mods) = ctx.input(|i| (i.events.clone(), i.modifiers));
    let rtl = app.grid.geo.is_some_and(|g| g.rtl);
    let page = app.grid.geo.map_or(20, |g| {
        let top = app.grid.rows.at(app.grid.rows.start(g.fr + 1) + g.scroll[1]);
        let bottom = app.grid.rows.at(app.grid.rows.start(g.fr + 1) + g.scroll[1] + (g.cells.height() as f64 - g.fh) / g.z);
        (bottom - top - 1).max(1)
    });
    for e in events {
        match e {
            Event::Text(t) if !mods.command && !(mods.alt && !mods.ctrl) && t != "\n" => {
                match &mut app.edit {
                    Some(e) => {
                        e.text.push_str(&t);
                        e.set_caret(e.text.chars().count());
                    }
                    None => app.start_edit(Some(t), true),
                }
            }
            Event::Ime(egui::ImeEvent::Commit(t)) => app.start_edit(Some(t), true),
            Event::Copy => app.cmds.push(Cmd::Copy),
            Event::Cut => app.cmds.push(Cmd::Cut),
            Event::Paste(t) => app.paste_event(&t),
            Event::Key { key, pressed: true, modifiers: m, .. } if app.edit.is_none() => {
                let v = app.view();
                let from = if m.shift { v.head } else { v.active };
                let sel = app.sel();
                let go = |app: &mut App, to: (i32, i32)| {
                    if m.shift {
                        app.view_mut().head = to;
                        app.grid.reveal = Some(to);
                    } else {
                        app.select_cell(to.0, to.1);
                    }
                };
                let arrow = match key {
                    Key::ArrowUp => Some((-1, 0)),
                    Key::ArrowDown => Some((1, 0)),
                    Key::ArrowLeft => Some((0, if rtl { 1 } else { -1 })),
                    Key::ArrowRight => Some((0, if rtl { -1 } else { 1 })),
                    _ => None,
                };
                if let Some(d) = arrow {
                    let to = if m.command {
                        app.edge(from, d)
                    } else {
                        // Leave a merged cell from its far side.
                        let base = app.doc.ws(app.doc.sheet()).merged_cell_containing(from.0, from.1).copied();
                        let (mut r, mut c) = from;
                        if let Some(b) = base.filter(|_| !m.shift) {
                            r = if d.0 > 0 { b.last_row() } else { r };
                            c = if d.1 > 0 { b.last_column() } else { c };
                        }
                        (
                            if d.0 != 0 { app.grid.rows.step(r, d.0) } else { r },
                            if d.1 != 0 { app.grid.cols.step(c, d.1) } else { c },
                        )
                    };
                    go(app, to);
                    continue;
                }
                match key {
                    Key::Home if m.command => go(app, (1, 1)),
                    Key::Home => go(app, (from.0, 1)),
                    Key::End if m.command => {
                        let u = app.doc.used(app.doc.sheet());
                        go(app, (u[2], u[3]));
                    }
                    Key::PageDown if !m.command => go(app, ((from.0 + page).min(MAX_ROW), from.1)),
                    Key::PageUp if !m.command => go(app, ((from.0 - page).max(1), from.1)),
                    Key::Enter | Key::Tab => app.advance(key == Key::Tab, m.shift),
                    Key::F2 => app.start_edit(None, false),
                    Key::F4 => {}
                    Key::Delete => app.cmds.push(Cmd::ClearContents),
                    Key::Backspace => app.start_edit(Some(String::new()), true),
                    Key::Escape => {
                        app.clip = None;
                        app.painter = None;
                        app.find = None;
                    }
                    Key::Semicolon if m.command => {
                        let now = chrono::DateTime::from_timestamp(ironcalc_base::get_milliseconds_since_epoch() / 1000, 0);
                        if let Some(d) = now {
                            app.start_edit(Some(d.format("%Y-%m-%d").to_string()), false);
                        }
                    }
                    Key::Space if m.command => app.view_mut().whole(true, sel),
                    Key::Space if m.shift => app.view_mut().whole(false, sel),
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

impl crate::app::View {
    fn whole(&mut self, cols: bool, sel: [i32; 4]) {
        if cols {
            (self.anchor, self.head) = ((1, sel[1]), (MAX_ROW, sel[3]));
        } else {
            (self.anchor, self.head) = ((sel[0], 1), (sel[2], MAX_COL));
        }
    }
}

impl App {
    /// Enter and Tab: walk inside a selection, or move one cell.
    pub fn advance(&mut self, tab: bool, back: bool) {
        let sel = self.sel();
        let v = self.view();
        let s = self.doc.sheet();
        let merged_one = self.doc.ws(s).merged_cell_containing(sel[0], sel[1]).is_some_and(|m| [m.row, m.column, m.last_row(), m.last_column()] == sel);
        let d = if back { -1 } else { 1 };
        if (sel[0] != sel[2] || sel[1] != sel[3]) && !merged_one {
            let (mut r, mut c) = v.active;
            for _ in 0..100_000 {
                if tab {
                    c += d;
                    if c > sel[3] { c = sel[1]; r += 1 } else if c < sel[1] { c = sel[3]; r -= 1 }
                    if r > sel[2] { r = sel[0] } else if r < sel[0] { r = sel[2] }
                } else {
                    r += d;
                    if r > sel[2] { r = sel[0]; c += 1 } else if r < sel[0] { r = sel[2]; c -= 1 }
                    if c > sel[3] { c = sel[1] } else if c < sel[1] { c = sel[3] }
                }
                if !self.doc.ws(s).is_covered_cell(r, c) && self.grid.rows.size(r) > 0.0 {
                    break;
                }
            }
            self.view_mut().active = (r, c);
            self.grid.reveal = Some((r, c));
            return;
        }
        let (r, c) = v.active;
        if tab {
            self.select_cell(r, self.grid.cols.step(if d > 0 { sel[3] } else { c }, d));
        } else {
            self.select_cell(self.grid.rows.step(if d > 0 { sel[2] } else { r }, d), c);
        }
    }
}

fn context_menu(app: &mut App, ui: &mut Ui) {
    use crate::app::{Dir, Merge};
    use crate::dialogs::Dialog;
    use crate::ribbon::{item, sub};
    ui.set_min_width(236.0);
    let on = app.grid.menu_on;
    let (r, c) = app.view().active;
    let s = app.doc.sheet();
    let sel = app.sel();
    let mut go: Option<Cmd> = None;
    let mut m = |ui: &mut Ui, icon: &str, text: &str, key: &str, cmd: Cmd| {
        if item(ui, icon, text, key) {
            go = Some(cmd);
        }
    };
    m(ui, ph::SCISSORS, "Cut", "Ctrl+X", Cmd::Cut);
    m(ui, ph::COPY, "Copy", "Ctrl+C", Cmd::Copy);
    m(ui, ph::CLIPBOARD_TEXT, "Paste", "Ctrl+V", Cmd::Paste(0));
    sub(ui, ph::CLIPBOARD, "Paste special", |ui| {
        m(ui, ph::NUMBER_SQUARE_ONE, "Values only", "Ctrl+Shift+V", Cmd::Paste(1));
        m(ui, ph::PAINT_BRUSH, "Formatting only", "", Cmd::Paste(2));
        m(ui, ph::SWAP, "Transpose rows and columns", "", Cmd::Paste(3));
    });
    ui.separator();
    match on {
        On::Rows => {
            let n = sel[2] - sel[0] + 1;
            let w = if n == 1 { "row".to_string() } else { format!("{n} rows") };
            m(ui, ph::ROWS_PLUS_TOP, &format!("Insert {w} above"), "Ctrl++", Cmd::Insert { rows: true, after: false });
            m(ui, ph::ROWS_PLUS_BOTTOM, &format!("Insert {w} below"), "", Cmd::Insert { rows: true, after: true });
            m(ui, ph::TRASH, &format!("Delete {w}"), "Ctrl+−", Cmd::Delete { rows: true });
            m(ui, ph::BACKSPACE, "Clear contents", "Del", Cmd::ClearContents);
            ui.separator();
            m(ui, ph::ARROWS_VERTICAL, "Row height…", "", Cmd::Dlg(Dialog::Size { rows: true, value: format!("{:.2}", app.grid.rows.size(r) * 0.75) }));
            m(ui, ph::ARROWS_IN_LINE_VERTICAL, "Fit height to contents", "", Cmd::AutofitRows);
            m(ui, ph::EYE_SLASH, "Hide", "Ctrl+9", Cmd::Hide { rows: true, hide: true });
            m(ui, ph::EYE, "Unhide", "", Cmd::Hide { rows: true, hide: false });
        }
        On::Cols => {
            let n = sel[3] - sel[1] + 1;
            let w = if n == 1 { "column".to_string() } else { format!("{n} columns") };
            m(ui, ph::COLUMNS_PLUS_LEFT, &format!("Insert {w} before"), "Ctrl++", Cmd::Insert { rows: false, after: false });
            m(ui, ph::COLUMNS_PLUS_RIGHT, &format!("Insert {w} after"), "", Cmd::Insert { rows: false, after: true });
            m(ui, ph::TRASH, &format!("Delete {w}"), "Ctrl+−", Cmd::Delete { rows: false });
            m(ui, ph::BACKSPACE, "Clear contents", "Del", Cmd::ClearContents);
            ui.separator();
            m(ui, ph::SORT_ASCENDING, "Sort A to Z", "", Cmd::Sort(true));
            m(ui, ph::SORT_DESCENDING, "Sort Z to A", "", Cmd::Sort(false));
            ui.separator();
            m(ui, ph::ARROWS_HORIZONTAL, "Column width…", "", Cmd::Dlg(Dialog::Size { rows: false, value: format!("{:.2}", app.grid.cols.size(c) / 7.0) }));
            m(ui, ph::ARROWS_IN_LINE_HORIZONTAL, "Fit width to contents", "", Cmd::AutofitCols);
            m(ui, ph::EYE_SLASH, "Hide", "Ctrl+0", Cmd::Hide { rows: false, hide: true });
            m(ui, ph::EYE, "Unhide", "", Cmd::Hide { rows: false, hide: false });
        }
        On::Cells => {
            sub(ui, ph::PLUS_SQUARE, "Insert", |ui| {
                m(ui, ph::ROWS_PLUS_TOP, "Row above", "", Cmd::Insert { rows: true, after: false });
                m(ui, ph::ROWS_PLUS_BOTTOM, "Row below", "", Cmd::Insert { rows: true, after: true });
                m(ui, ph::COLUMNS_PLUS_LEFT, "Column before", "", Cmd::Insert { rows: false, after: false });
                m(ui, ph::COLUMNS_PLUS_RIGHT, "Column after", "", Cmd::Insert { rows: false, after: true });
                ui.separator();
                m(ui, ph::ARROW_LINE_DOWN, "Cells, shift the rest down", "Ctrl++", Cmd::InsertCells { down: true });
                m(ui, ph::ARROW_LINE_RIGHT, "Cells, shift the rest along", "", Cmd::InsertCells { down: false });
            });
            sub(ui, ph::MINUS_SQUARE, "Delete", |ui| {
                m(ui, ph::ROWS, "Entire row", "", Cmd::Delete { rows: true });
                m(ui, ph::COLUMNS, "Entire column", "", Cmd::Delete { rows: false });
                ui.separator();
                m(ui, ph::ARROW_LINE_UP, "Cells, shift the rest up", "Ctrl+−", Cmd::DeleteCells { up: true });
                m(ui, ph::ARROW_LINE_LEFT, "Cells, shift the rest back", "", Cmd::DeleteCells { up: false });
            });
            sub(ui, ph::ERASER, "Clear", |ui| {
                m(ui, ph::BACKSPACE, "Contents", "Del", Cmd::ClearContents);
                m(ui, ph::PAINT_BRUSH, "Formatting", "", Cmd::ClearFormats);
                m(ui, ph::ERASER, "Everything", "", Cmd::ClearAll);
            });
            sub(ui, ph::ARROW_FAT_LINES_DOWN, "Fill", |ui| {
                m(ui, ph::ARROW_DOWN, "Down", "Ctrl+D", Cmd::Fill(Dir::Down));
                m(ui, ph::ARROW_RIGHT, "Right", "Ctrl+R", Cmd::Fill(Dir::Right));
                m(ui, ph::ARROW_UP, "Up", "", Cmd::Fill(Dir::Up));
                m(ui, ph::ARROW_LEFT, "Left", "", Cmd::Fill(Dir::Left));
                ui.separator();
                m(ui, ph::LIST_NUMBERS, "Number 1, 2, 3…", "", Cmd::NumberRows);
                m(ui, ph::STEPS, "Series…", "", Cmd::Dlg(Dialog::series()));
            });
            ui.separator();
            sub(ui, ph::ARROWS_MERGE, "Merge", |ui| {
                m(ui, ph::TEXT_ALIGN_CENTER, "Merge and center", "", Cmd::Merge(Merge::Center));
                m(ui, ph::ARROWS_MERGE, "Merge cells", "", Cmd::Merge(Merge::Cells));
                m(ui, ph::ROWS, "Merge each row", "", Cmd::Merge(Merge::Across));
            });
            m(ui, ph::ARROWS_SPLIT, "Unmerge cells", "", Cmd::Unmerge);
            m(ui, ph::SPLIT_HORIZONTAL, "Split text to columns…", "", Cmd::Dlg(Dialog::split()));
            ui.separator();
            sub(ui, ph::FUNNEL, "Sort and filter", |ui| {
                m(ui, ph::SORT_ASCENDING, "Sort A to Z", "", Cmd::Sort(true));
                m(ui, ph::SORT_DESCENDING, "Sort Z to A", "", Cmd::Sort(false));
                m(ui, ph::FUNNEL, "Filter on or off", "Ctrl+Shift+L", Cmd::Filter);
            });
            m(ui, ph::PALETTE, "Format cells…", "Ctrl+1", Cmd::Dlg(Dialog::format()));
            m(ui, ph::TAG, "Define name…", "", Cmd::Dlg(Dialog::names()));
            if app.doc.ws(s).links.contains_key(&(r, c)) {
                m(ui, ph::ARROW_SQUARE_OUT, "Open link", "Ctrl+Click", Cmd::OpenLink);
                m(ui, ph::LINK_BREAK, "Remove link", "", Cmd::ClearLink);
            } else {
                m(ui, ph::LINK, "Link…", "Ctrl+K", Cmd::Dlg(Dialog::link()));
            }
        }
    }
    if let Some(c) = go {
        app.cmds.push(c);
        ui.close();
    }
}

#[cfg(test)]
mod tests {
    use super::{Axis, MAX_ROW};
    #[test]
    fn axis_skips_hidden_and_finds_positions() {
        let a = Axis::new(10.0, 100, vec![(2, 0.0), (3, 0.0), (5, 30.0)]);
        assert_eq!(a.start(4), 10.0);
        assert_eq!(a.at(10.0), 4);
        assert_eq!(a.at(25.0), 5);
        assert_eq!(a.start(6), 50.0);
        assert_eq!(a.visible(0.0, 51.0, 100), vec![1, 4, 5, 6]);
        assert_eq!(a.step(1, 1), 4);
        assert_eq!(a.step(4, -1), 1);
    }

    #[test]
    fn uneven_rows_are_listed_once_and_in_order() {
        let sizes = [20.0, 31.8, 46.733333333333334, 61.666666666666664, 0.0, 76.6];
        let a = Axis::new(20.0, MAX_ROW, (1..=25_000).map(|i| (i, sizes[(i * 7 % 11 % 6) as usize])).collect());
        for n in 0..20_000 {
            let from = n as f64 * 37.3;
            let v = a.visible(from, from + 600.0, MAX_ROW);
            assert!(v.windows(2).all(|w| w[0] < w[1]) && v.iter().all(|&i| a.size(i) > 0.0));
            assert!(a.start(v[0]) <= from && a.start(v[v.len() - 1] + 1) >= from + 599.9, "{from}: {v:?}");
        }
        assert_eq!(a.visible(0.0, 0.0, 5), Vec::<i32>::new());
        assert_eq!(Axis::new(20.0, 9, vec![(2, 0.0)]).visible(0.0, 1e9, 4), [1, 3, 4]);
    }
}
