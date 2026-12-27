//! A light formula tokenizer: enough to colour references while typing, to insert ranges
//! by clicking, and to move relative references.

use std::ops::Range;

use crate::carry::col_name;
use crate::doc::{MAX_COL, MAX_ROW};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RefCell {
    pub row: Option<(i32, bool)>, // number, absolute?
    pub col: Option<(i32, bool)>,
}

impl RefCell {
    pub fn moved(&self, dr: i32, dc: i32) -> Option<String> {
        let mut s = String::new();
        if let Some((c, abs)) = self.col {
            let c = if abs { c } else { c + dc };
            if !(1..=MAX_COL).contains(&c) {
                return None;
            }
            s.push_str(if abs { "$" } else { "" });
            s.push_str(&col_name(c));
        }
        if let Some((r, abs)) = self.row {
            let r = if abs { r } else { r + dr };
            if !(1..=MAX_ROW).contains(&r) {
                return None;
            }
            s.push_str(if abs { "$" } else { "" });
            s.push_str(&r.to_string());
        }
        Some(s)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    /// `span` covers the cells only, `full` includes the sheet name.
    Ref { span: Range<usize>, full: Range<usize>, sheet: Option<String>, cells: Vec<RefCell> },
    Func(Range<usize>),
    Text(Range<usize>),
    Number(Range<usize>),
    Other(Range<usize>),
}

fn parse_cell(b: &[u8], mut i: usize) -> Option<(RefCell, usize)> {
    let start = i;
    let mut abs1 = false;
    if b.get(i) == Some(&b'$') {
        abs1 = true;
        i += 1;
    }
    let mut col = 0i32;
    let mut n = 0;
    while let Some(c) = b.get(i).filter(|c| c.is_ascii_alphabetic()) {
        col = col * 26 + (c.to_ascii_uppercase() - b'A') as i32 + 1;
        i += 1;
        n += 1;
        if n > 3 {
            return None;
        }
    }
    let col = (n > 0).then_some((col, abs1));
    if col.is_some_and(|c| c.0 > MAX_COL) {
        return None;
    }
    let mut abs2 = col.is_none() && abs1;
    if col.is_some() && b.get(i) == Some(&b'$') {
        abs2 = true;
        i += 1;
    }
    let mut row = 0i32;
    let mut d = 0;
    while let Some(c) = b.get(i).filter(|c| c.is_ascii_digit()) {
        row = row * 10 + (c - b'0') as i32;
        i += 1;
        d += 1;
        if d > 7 {
            return None;
        }
    }
    if d > 0 && !(1..=MAX_ROW).contains(&row) || (d == 0 && abs2) || i == start {
        return None;
    }
    Some((RefCell { row: (d > 0).then_some((row, abs2)), col }, i))
}

/// Parses `A1`, `$A$1:B2`, `A:C` or `3:5` at byte `i`.
fn parse_range(b: &[u8], i: usize) -> Option<(Vec<RefCell>, usize)> {
    let word = |i: usize| b.get(i).is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'(' | b'[') || *c >= 128);
    let (a, e) = parse_cell(b, i)?;
    if b.get(e) == Some(&b':') {
        if let Some((z, e2)) = parse_cell(b, e + 1) {
            if a.row.is_some() == z.row.is_some() && a.col.is_some() == z.col.is_some() && !word(e2) {
                return Some((vec![a, z], e2));
            }
        }
    }
    (a.row.is_some() && a.col.is_some() && !word(e) && b.get(e) != Some(&b'!')).then(|| (vec![a], e))
}

pub fn tokens(f: &str) -> Vec<Tok> {
    let mut out = vec![];
    if !f.starts_with('=') {
        return out;
    }
    let b = f.as_bytes();
    let mut i = 1;
    while i < b.len() {
        let s = i;
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() {
                    if b[i] == b'"' {
                        i += 1;
                        if b.get(i) != Some(&b'"') {
                            break;
                        }
                    }
                    i += 1;
                }
                i = i.min(b.len());
                out.push(Tok::Text(s..i));
            }
            b'\'' => {
                i += 1;
                while i < b.len() {
                    if b[i] == b'\'' {
                        i += 1;
                        if b.get(i) != Some(&b'\'') {
                            break;
                        }
                    }
                    i += 1;
                }
                i = i.min(b.len());
                if b.get(i) == Some(&b'!') {
                    if let Some((cells, e)) = parse_range(b, i + 1) {
                        let sheet = f[s + 1..i - 1].replace("''", "'");
                        out.push(Tok::Ref { span: i + 1..e, full: s..e, sheet: Some(sheet), cells });
                        i = e;
                        continue;
                    }
                }
                out.push(Tok::Other(s..i));
            }
            c if c.is_ascii_alphanumeric() || c == b'$' || c == b'_' || c >= 128 => {
                if let Some((cells, e)) = parse_range(b, i) {
                    out.push(Tok::Ref { span: s..e, full: s..e, sheet: None, cells });
                    i = e;
                    continue;
                }
                while i < b.len()
                    && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'_' | b'.' | b'$') || b[i] >= 128)
                {
                    i += 1;
                }
                if b.get(i) == Some(&b'!') {
                    if let Some((cells, e)) = parse_range(b, i + 1) {
                        out.push(Tok::Ref { span: i + 1..e, full: s..e, sheet: Some(f[s..i].into()), cells });
                        i = e;
                        continue;
                    }
                }
                // Structured references: skip Table1[...]
                if b.get(i) == Some(&b'[') {
                    let mut depth = 0;
                    while i < b.len() {
                        depth += match b[i] { b'[' => 1, b']' => -1, _ => 0 };
                        i += 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    out.push(Tok::Other(s..i));
                } else if b.get(i) == Some(&b'(') {
                    out.push(Tok::Func(s..i));
                } else if c.is_ascii_digit() {
                    out.push(Tok::Number(s..i));
                } else {
                    out.push(Tok::Other(s..i));
                }
            }
            _ => {
                i += 1;
                out.push(Tok::Other(s..i));
            }
        }
        // Never stop inside a multi-byte character.
        while !f.is_char_boundary(i) {
            i += 1;
        }
    }
    out
}

/// `[r1, c1, r2, c2]` of parsed cells, whole rows/columns expanded.
pub fn bounds(cells: &[RefCell]) -> [i32; 4] {
    let (a, z) = (cells[0], *cells.last().unwrap());
    let get = |v: Option<(i32, bool)>, d: i32| v.map_or(d, |x| x.0);
    let (r1, r2) = (get(a.row, 1), get(z.row, MAX_ROW));
    let (c1, c2) = (get(a.col, 1), get(z.col, MAX_COL));
    [r1.min(r2), c1.min(c2), r1.max(r2), c1.max(c2)]
}

pub fn range_name(r: [i32; 4]) -> String {
    if r[0] == 1 && r[2] == MAX_ROW {
        format!("{}:{}", col_name(r[1]), col_name(r[3]))
    } else if r[1] == 1 && r[3] == MAX_COL {
        format!("{}:{}", r[0], r[2])
    } else if r[0] == r[2] && r[1] == r[3] {
        format!("{}{}", col_name(r[1]), r[0])
    } else {
        format!("{}{}:{}{}", col_name(r[1]), r[0], col_name(r[3]), r[2])
    }
}

/// The function whose arguments surround byte `at`, and which argument that is.
pub fn enclosing_call(f: &str, at: usize) -> Option<(String, usize)> {
    let mut stack: Vec<(Option<String>, usize)> = vec![];
    let mut func = None;
    for t in tokens(f) {
        let r = match &t {
            Tok::Ref { full, .. } => full.clone(),
            Tok::Func(r) | Tok::Text(r) | Tok::Number(r) | Tok::Other(r) => r.clone(),
        };
        if r.end > at {
            break;
        }
        match (&t, &f[r.clone()]) {
            (Tok::Func(_), n) => {
                func = Some(n.to_uppercase());
                continue;
            }
            (Tok::Other(_), "(") => stack.push((func.take(), 0)),
            (Tok::Other(_), ")") => {
                stack.pop();
            }
            (Tok::Other(_), ",") => {
                if let Some(s) = stack.last_mut() {
                    s.1 += 1;
                }
            }
            _ => {}
        }
        func = None;
    }
    stack.into_iter().rev().find_map(|(n, i)| n.map(|n| (n, i)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::shift_formula;

    #[test]
    fn shifts_only_relative_references() {
        assert_eq!(shift_formula("=A1+$B$2*C$3", 1, 1), "=B2+$B$2*D$3");
        assert_eq!(shift_formula("=SUM(A1:B2)&\"A1\"", 2, 0), "=SUM(A3:B4)&\"A1\"");
        assert_eq!(shift_formula("='My Sheet'!A1+Data!B2", 1, 0), "='My Sheet'!A2+Data!B3");
        assert_eq!(shift_formula("=A1", -1, 0), "=#REF!");
        assert_eq!(shift_formula("=SUM(A:A)+LOG10(4)", 5, 1), "=SUM(B:B)+LOG10(4)");
        assert_eq!(shift_formula("=T1[[#All],[B2]]+é", 1, 0), "=T1[[#All],[B2]]+é");
    }

    #[test]
    fn finds_the_call_around_the_caret() {
        let f = "=IF(A1>2,SUM(B1,B2";
        assert_eq!(enclosing_call(f, f.len()), Some(("SUM".into(), 1)));
        assert_eq!(enclosing_call(f, 9), Some(("IF".into(), 1)));
        assert_eq!(enclosing_call("=A1", 3), None);
    }
}
