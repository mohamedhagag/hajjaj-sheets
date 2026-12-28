//! Typing into cells: the in-cell editor, the formula bar, pointing at ranges and
//! function completion.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    self, pos2, text::{CCursor, CCursorRange, LayoutJob}, vec2, Color32, Context, FontId, Galley, Key,
    Modifiers, Rect, Stroke, StrokeKind, TextEdit, TextFormat, Ui,
};

use crate::app::{quote, App};
use crate::bidi;
use crate::doc::Doc;
use crate::grid::{Geo, REF_COLORS};
use crate::refs::{bounds, enclosing_call, range_name, tokens, Tok};

pub struct Edit {
    pub sheet: u32,
    pub row: i32,
    pub col: i32,
    pub text: String,
    orig: String,
    /// In characters.
    pub caret: usize,
    want: Option<usize>,
    /// Started by typing: arrow keys leave the cell instead of moving the caret.
    pub quick: bool,
    pub in_bar: bool,
    /// Character span of the reference being pointed at, and its corners.
    point: Option<(usize, usize, (i32, i32), (i32, i32))>,
    ac: usize,
    ac_moved: bool,
    ac_closed: bool,
}

/// name, arguments, what it does
pub const HELP: &[(&str, &str, &str)] = &[
    ("ABS", "number", "The number without its sign"),
    ("AND", "logical1, [logical2], …", "TRUE if every condition is true"),
    ("AVERAGE", "number1, [number2], …", "The mean of the numbers"),
    ("AVERAGEIF", "range, criteria, [average_range]", "The mean of cells that meet a condition"),
    ("AVERAGEIFS", "average_range, criteria_range1, criteria1, …", "The mean of cells that meet several conditions"),
    ("CEILING", "number, significance", "Rounds up to a multiple"),
    ("CHOOSE", "index, value1, [value2], …", "Picks a value by position"),
    ("COLUMN", "[reference]", "The column number of a reference"),
    ("CONCAT", "text1, [text2], …", "Joins text"),
    ("CONCATENATE", "text1, [text2], …", "Joins text"),
    ("COUNT", "value1, [value2], …", "How many cells contain numbers"),
    ("COUNTA", "value1, [value2], …", "How many cells are not empty"),
    ("COUNTBLANK", "range", "How many cells are empty"),
    ("COUNTIF", "range, criteria", "How many cells meet a condition"),
    ("COUNTIFS", "criteria_range1, criteria1, …", "How many cells meet several conditions"),
    ("DATE", "year, month, day", "A date from its parts"),
    ("DATEDIF", "start_date, end_date, unit", "Time between dates: \"Y\", \"M\" or \"D\""),
    ("DAY", "date", "The day of the month"),
    ("DAYS", "end_date, start_date", "Days between two dates"),
    ("EDATE", "start_date, months", "The same day some months later"),
    ("EOMONTH", "start_date, months", "The last day of a month"),
    ("EXACT", "text1, text2", "TRUE if two texts are identical"),
    ("FILTER", "array, include, [if_empty]", "The rows that meet a condition"),
    ("FIND", "find_text, within_text, [start_num]", "Position of text, case-sensitive"),
    ("FLOOR", "number, significance", "Rounds down to a multiple"),
    ("FV", "rate, nper, pmt, [pv], [type]", "Future value of an investment"),
    ("HLOOKUP", "lookup_value, table_array, row_index_num, [range_lookup]", "Looks along the first row"),
    ("IF", "logical_test, value_if_true, [value_if_false]", "One result or another"),
    ("IFERROR", "value, value_if_error", "A fallback when a formula fails"),
    ("IFNA", "value, value_if_na", "A fallback for #N/A"),
    ("IFS", "logical_test1, value_if_true1, …", "The result of the first true condition"),
    ("INDEX", "array, row_num, [column_num]", "The value at a position"),
    ("INDIRECT", "ref_text, [a1]", "A reference written as text"),
    ("INT", "number", "Rounds down to a whole number"),
    ("IRR", "values, [guess]", "Internal rate of return"),
    ("ISBLANK", "value", "TRUE if a cell is empty"),
    ("ISERROR", "value", "TRUE for any error"),
    ("ISNUMBER", "value", "TRUE for numbers"),
    ("ISTEXT", "value", "TRUE for text"),
    ("LARGE", "array, k", "The k-th largest number"),
    ("LEFT", "text, [num_chars]", "The first characters"),
    ("LEN", "text", "How many characters"),
    ("LET", "name1, value1, calculation", "Names a value inside a formula"),
    ("LOOKUP", "lookup_value, lookup_vector, [result_vector]", "Looks up a value"),
    ("LOWER", "text", "Lower case"),
    ("MATCH", "lookup_value, lookup_array, [match_type]", "The position of a value"),
    ("MAX", "number1, [number2], …", "The largest number"),
    ("MAXIFS", "max_range, criteria_range1, criteria1, …", "The largest number that meets conditions"),
    ("MEDIAN", "number1, [number2], …", "The middle number"),
    ("MID", "text, start_num, num_chars", "Characters from the middle"),
    ("MIN", "number1, [number2], …", "The smallest number"),
    ("MINIFS", "min_range, criteria_range1, criteria1, …", "The smallest number that meets conditions"),
    ("MOD", "number, divisor", "The remainder of a division"),
    ("MONTH", "date", "The month, 1 to 12"),
    ("NETWORKDAYS", "start_date, end_date, [holidays]", "Working days between dates"),
    ("NOT", "logical", "Reverses TRUE and FALSE"),
    ("NOW", "", "The current date and time"),
    ("NPV", "rate, value1, [value2], …", "Net present value"),
    ("OFFSET", "reference, rows, cols, [height], [width]", "A range shifted from another"),
    ("OR", "logical1, [logical2], …", "TRUE if any condition is true"),
    ("PMT", "rate, nper, pv, [fv], [type]", "The payment of a loan"),
    ("POWER", "number, power", "A number raised to a power"),
    ("PRODUCT", "number1, [number2], …", "Multiplies the numbers"),
    ("PROPER", "text", "Capitalises Each Word"),
    ("PV", "rate, nper, pmt, [fv], [type]", "Present value of an investment"),
    ("RAND", "", "A random number from 0 to 1"),
    ("RANDBETWEEN", "bottom, top", "A random whole number"),
    ("RANK", "number, ref, [order]", "The rank of a number in a list"),
    ("REPLACE", "old_text, start_num, num_chars, new_text", "Replaces by position"),
    ("RIGHT", "text, [num_chars]", "The last characters"),
    ("ROUND", "number, num_digits", "Rounds to a number of digits"),
    ("ROUNDDOWN", "number, num_digits", "Rounds towards zero"),
    ("ROUNDUP", "number, num_digits", "Rounds away from zero"),
    ("ROW", "[reference]", "The row number of a reference"),
    ("SEARCH", "find_text, within_text, [start_num]", "Position of text, any case"),
    ("SEQUENCE", "rows, [columns], [start], [step]", "A list of consecutive numbers"),
    ("SMALL", "array, k", "The k-th smallest number"),
    ("SORT", "array, [sort_index], [sort_order], [by_col]", "A sorted copy of a range"),
    ("SQRT", "number", "Square root"),
    ("STDEV.S", "number1, [number2], …", "Standard deviation of a sample"),
    ("SUBSTITUTE", "text, old_text, new_text, [instance_num]", "Replaces text"),
    ("SUBTOTAL", "function_num, ref1, …", "A total that ignores filtered rows"),
    ("SUM", "number1, [number2], …", "Adds the numbers"),
    ("SUMIF", "range, criteria, [sum_range]", "Adds cells that meet a condition"),
    ("SUMIFS", "sum_range, criteria_range1, criteria1, …", "Adds cells that meet several conditions"),
    ("SUMPRODUCT", "array1, [array2], …", "Adds the products of ranges"),
    ("SWITCH", "expression, value1, result1, …, [default]", "Matches a value against a list"),
    ("TEXT", "value, format_text", "Formats a number as text"),
    ("TEXTJOIN", "delimiter, ignore_empty, text1, …", "Joins text with a separator"),
    ("TODAY", "", "Today's date"),
    ("TRIM", "text", "Removes extra spaces"),
    ("UNIQUE", "array, [by_col], [exactly_once]", "The distinct values"),
    ("UPPER", "text", "Upper case"),
    ("VALUE", "text", "Text converted to a number"),
    ("VLOOKUP", "lookup_value, table_array, col_index_num, [range_lookup]", "Looks down the first column"),
    ("WEEKDAY", "date, [return_type]", "The day of the week"),
    ("WORKDAY", "start_date, days, [holidays]", "A date some working days away"),
    ("XLOOKUP", "lookup_value, lookup_array, return_array, [if_not_found], [match_mode], [search_mode]", "Looks up a value in any direction"),
    ("YEAR", "date", "The year"),
];

pub fn help(name: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    HELP.iter().find(|h| h.0 == name)
}

fn byte(s: &str, ch: usize) -> usize {
    s.char_indices().nth(ch).map_or(s.len(), |x| x.0)
}

impl Edit {
    pub fn is_formula(&self) -> bool {
        self.text.starts_with('=')
    }
    pub fn set_caret(&mut self, c: usize) {
        self.caret = c;
        self.want = Some(c);
    }

    fn insert(&mut self, s: &str) {
        let at = byte(&self.text, self.caret);
        self.text.insert_str(at, s);
        self.set_caret(self.caret + s.chars().count());
        self.point = None;
    }

    /// Distinct references with the colour each is drawn in.
    fn refs(&self) -> Vec<(Range<usize>, Option<String>, [i32; 4], Color32)> {
        let mut seen: Vec<(Option<String>, [i32; 4])> = vec![];
        tokens(&self.text)
            .into_iter()
            .filter_map(|t| match t {
                Tok::Ref { full, sheet, cells, .. } => {
                    let k = (sheet.clone(), bounds(&cells));
                    let i = seen.iter().position(|x| *x == k).unwrap_or_else(|| {
                        seen.push(k.clone());
                        seen.len() - 1
                    });
                    Some((full, sheet, k.1, REF_COLORS[i % REF_COLORS.len()]))
                }
                _ => None,
            })
            .collect()
    }

    pub fn ref_boxes(&self, doc: &Doc, showing: u32) -> Vec<([i32; 4], Color32)> {
        let name = &doc.ws(showing).name;
        self.refs()
            .into_iter()
            .filter(|(_, s, ..)| match s {
                Some(s) => s.eq_ignore_ascii_case(name),
                None => showing == self.sheet,
            })
            .map(|(_, _, r, c)| (r, c))
            .collect()
    }

    /// The partial function name before the caret.
    fn word(&self) -> Option<(usize, String)> {
        if !self.is_formula() {
            return None;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let end = self.caret.min(chars.len());
        let mut start = end;
        while start > 0 && (chars[start - 1].is_alphanumeric() || matches!(chars[start - 1], '_' | '.')) {
            start -= 1;
        }
        let w: String = chars[start..end].iter().collect();
        let before_ok = start > 0 && "=(,+-*/^&<>:;{ ".contains(chars[start - 1]);
        let next_ok = chars.get(end).is_none_or(|c| !c.is_alphanumeric() && *c != '(');
        let in_text = chars[..start].iter().filter(|c| **c == '"').count() % 2 == 1;
        (before_ok && next_ok && !in_text && w.starts_with(|c: char| c.is_alphabetic())).then_some((start, w.to_uppercase()))
    }
}

impl App {
    /// Opens the editor on the active cell, replacing its content if `text` is given.
    pub fn start_edit(&mut self, text: Option<String>, quick: bool) {
        let (row, col) = self.view().active;
        let sheet = self.doc.sheet();
        let orig = self.doc.content(sheet, row, col);
        let text = text.unwrap_or_else(|| orig.clone());
        let n = text.chars().count();
        self.edit = Some(Edit {
            sheet, row, col, text, orig,
            caret: n,
            want: Some(n),
            quick,
            in_bar: false,
            point: None,
            ac: 0,
            ac_moved: false,
            ac_closed: false,
        });
        self.grid.reveal = Some((row, col));
        self.clip = None;
        self.name_box = None;
    }

    /// Commits if editing. False means the edit was refused and stays open.
    pub fn finish_edit(&mut self, ctx: &Context) -> bool {
        self.edit.is_none() || self.commit(ctx)
    }

    pub fn commit(&mut self, ctx: &Context) -> bool {
        self.commit_to(ctx, false)
    }

    fn commit_to(&mut self, ctx: &Context, all: bool) -> bool {
        let Some(mut e) = self.edit.take() else { return true };
        let _ = self.doc.m.set_selected_sheet(e.sheet);
        if e.is_formula() && e.text.len() > 1 {
            // Close what was left open, like Excel does.
            let mut open = 0i32;
            for t in tokens(&e.text) {
                if let Tok::Other(r) = t {
                    open += match &e.text[r] { "(" => 1, ")" => -1, _ => 0 };
                }
            }
            e.text.push_str(&")".repeat(open.max(0) as usize));
        }
        if e.text == e.orig && !all {
            return true;
        }
        let depth = self.doc.undo_depth();
        let sel = self.sel();
        let mut r = self.doc.set(e.sheet, e.row, e.col, &e.text);
        if r.is_ok() && e.text.contains('\n') {
            r = self.doc.style(e.sheet, [e.row, e.col, e.row, e.col], "alignment.wrap_text", "true");
            self.grow_rows(ctx, [e.row, e.col, e.row, e.col]);
        }
        if r.is_ok() && all {
            let src = self.doc.cell(e.sheet, e.row, e.col);
            let b = self.doc.clamp_if_full(e.sheet, sel);
            let mut out = HashMap::new();
            for r in b[0]..=b[2] {
                for c in b[1]..=b[3] {
                    if (r, c) != (e.row, e.col) && !self.doc.ws(e.sheet).is_covered_cell(r, c) {
                        let mut cell = self.doc.cell(e.sheet, r, c);
                        cell.text = crate::doc::shift_formula(&src.text, r - e.row, c - e.col);
                        cell.is_spill = false;
                        out.insert((r, c), cell);
                    }
                }
            }
            r = self.doc.tx(|t| Doc::write_cells(t, e.sheet, out));
        }
        self.doc.join_since(depth);
        // Typing over a table keeps its filter, sorting etc.; only errors stop here.
        if let Err(msg) = r {
            self.check(Err(msg));
            self.edit = Some(e);
            return false;
        }
        true
    }

    pub fn insert_function(&mut self, f: &str) {
        if self.edit.is_none() {
            self.start_edit(Some("=".into()), false);
        }
        let e = self.edit.as_mut().unwrap();
        if !e.is_formula() {
            e.text = "=".into();
            e.set_caret(1);
        }
        e.insert(&format!("{f}()"));
        e.set_caret(e.caret - 1);
    }

    // --------------------------------------------------------------- pointing

    pub fn can_point(&self) -> bool {
        self.edit.as_ref().is_some_and(|e| {
            e.is_formula()
                && (e.point.is_some_and(|p| p.1 == e.caret)
                    || e.text.chars().take(e.caret).filter(|c| *c != ' ').last().is_some_and(|c| "=(,+-*/^&<>:;{".contains(c)))
        })
    }

    pub fn point_at(&mut self, cell: (i32, i32), extend: bool) {
        let anchor = self.edit.as_ref().and_then(|e| e.point).filter(|_| extend).map_or(cell, |p| p.2);
        let r = self.grow([anchor.0.min(cell.0), anchor.1.min(cell.1), anchor.0.max(cell.0), anchor.1.max(cell.1)]);
        self.point_range(r);
        if let Some(p) = self.edit.as_mut().and_then(|e| e.point.as_mut()) {
            p.2 = anchor;
            p.3 = cell;
        }
    }

    pub fn point_range(&mut self, r: [i32; 4]) {
        let showing = self.doc.sheet();
        let prefix = self.edit.as_ref().filter(|e| e.sheet != showing).map(|_| format!("{}!", quote(&self.doc.ws(showing).name)));
        let Some(e) = &mut self.edit else { return };
        // A merged cell is referred to by its corner.
        let one = self.doc.ws(showing).merged_cell_containing(r[0], r[1]).is_some_and(|m| [m.row, m.column, m.last_row(), m.last_column()] == r);
        let name = format!("{}{}", prefix.unwrap_or_default(), range_name(if one { [r[0], r[1], r[0], r[1]] } else { r }));
        let (a, b) = e.point.filter(|p| p.1 == e.caret).map_or((e.caret, e.caret), |p| (p.0, p.1));
        let (x, y) = (byte(&e.text, a), byte(&e.text, b));
        e.text.replace_range(x..y, &name);
        let end = a + name.chars().count();
        e.set_caret(end);
        e.point = Some((a, end, (r[0], r[1]), (r[2], r[3])));
    }

    // ------------------------------------------------------------- completion

    fn completions(&self) -> Vec<String> {
        let Some(e) = &self.edit else { return vec![] };
        if e.ac_closed {
            return vec![];
        }
        let Some((_, w)) = e.word() else { return vec![] };
        let names = self.doc.m.get_defined_name_list();
        let mut v: Vec<String> = names.into_iter().map(|n| n.0).filter(|n| n.to_uppercase().starts_with(&w) && n.to_uppercase() != w && !n.starts_with("_xlnm")).collect();
        // Common functions first, then the rest alphabetically.
        let (mut known, rest): (Vec<_>, Vec<_>) =
            self.functions.iter().filter(|f| f.starts_with(&w)).cloned().partition(|f| help(f).is_some());
        known.extend(rest);
        const TOP: [&str; 8] = ["SUM", "AVERAGE", "COUNT", "IF", "MAX", "MIN", "VLOOKUP", "ROUND"];
        known.sort_by_key(|f| (*f != w, !TOP.contains(&f.as_str())));
        v.extend(known);
        v.truncate(9);
        v
    }

    fn accept(&mut self, name: &str) {
        let is_fn = self.functions.iter().any(|f| f == name);
        let Some(e) = &mut self.edit else { return };
        let Some((start, _)) = e.word() else { return };
        let (a, b) = (byte(&e.text, start), byte(&e.text, e.caret));
        let s = if is_fn { format!("{name}(") } else { name.to_string() };
        e.text.replace_range(a..b, &s);
        e.set_caret(start + s.chars().count());
        e.ac = 0;
        e.ac_moved = false;
    }

    /// Keys the editor handles itself, taken before the text field sees them.
    pub fn editor_keys(&mut self, ctx: &Context) {
        if self.edit.is_none() || self.dialog.is_some() {
            return;
        }
        let list = self.completions();
        let press = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if press(Modifiers::NONE, Key::Escape) {
            if list.is_empty() {
                let s = self.edit.take().map(|e| e.sheet).unwrap();
                let _ = self.doc.m.set_selected_sheet(s);
            } else {
                self.edit.as_mut().unwrap().ac_closed = true;
            }
            return;
        }
        if !list.is_empty() {
            let n = list.len();
            let e = self.edit.as_mut().unwrap();
            e.ac = e.ac.min(n - 1);
            if press(Modifiers::NONE, Key::ArrowDown) {
                e.ac = (e.ac + 1) % n;
                e.ac_moved = true;
            }
            if press(Modifiers::NONE, Key::ArrowUp) {
                e.ac = (e.ac + n - 1) % n;
                e.ac_moved = true;
            }
            let (i, moved) = (e.ac, e.ac_moved);
            if press(Modifiers::NONE, Key::Tab) || (moved && press(Modifiers::NONE, Key::Enter)) {
                let name = list[i].clone();
                self.accept(&name);
                return;
            }
        }
        if press(Modifiers::ALT, Key::Enter) {
            self.edit.as_mut().unwrap().insert("\n");
            return;
        }
        if press(Modifiers::COMMAND, Key::Enter) {
            self.commit_to(ctx, true);
            return;
        }
        for (k, tab) in [(Key::Enter, false), (Key::Tab, true)] {
            for (m, back) in [(Modifiers::SHIFT, true), (Modifiers::NONE, false)] {
                if press(m, k) {
                    if self.commit(ctx) {
                        self.advance(tab, back);
                    }
                    return;
                }
            }
        }
        let e = self.edit.as_mut().unwrap();
        if press(Modifiers::NONE, Key::F2) {
            e.quick = !e.quick;
        }
        if press(Modifiers::NONE, Key::F4) && e.is_formula() {
            // Excel's caret counts right after a reference as "in" it.
            if let Ok((t, _, end)) = self.doc.m.cycle_reference(&e.text, e.caret, e.caret) {
                e.text = t;
                e.set_caret(end.max(0) as usize);
                e.point = None;
            }
            return;
        }
        let rtl = self.grid.geo.is_some_and(|g| g.rtl);
        let dirs: [(Key, (i32, i32)); 4] = [
            (Key::ArrowUp, (-1, 0)),
            (Key::ArrowDown, (1, 0)),
            (Key::ArrowLeft, (0, if rtl { 1 } else { -1 })),
            (Key::ArrowRight, (0, if rtl { -1 } else { 1 })),
        ];
        if self.edit.as_ref().unwrap().quick {
            for (k, d) in dirs {
                let shift = press(Modifiers::SHIFT, k);
                if !shift && !press(Modifiers::NONE, k) {
                    continue;
                }
                if self.can_point() {
                    let e = self.edit.as_ref().unwrap();
                    let from = e.point.map_or((e.row, e.col), |p| p.3);
                    let to = (self.grid.rows.step(from.0, d.0), self.grid.cols.step(from.1, d.1));
                    let to = (if d.0 == 0 { from.0 } else { to.0 }, if d.1 == 0 { from.1 } else { to.1 });
                    self.point_at(to, shift);
                    self.grid.reveal = Some(to);
                } else if self.commit(ctx) {
                    let (r, c) = self.view().active;
                    let r2 = if d.0 != 0 { self.grid.rows.step(r, d.0) } else { r };
                    let c2 = if d.1 != 0 { self.grid.cols.step(c, d.1) } else { c };
                    self.select_cell(r2, c2);
                }
                return;
            }
        } else if bidi::is_rtl(&self.edit.as_ref().unwrap().text) {
            // In right-to-left text the arrow keys should follow the eye, not the string.
            ctx.input_mut(|i| {
                for ev in &mut i.events {
                    if let egui::Event::Key { key, .. } = ev {
                        *key = match *key {
                            Key::ArrowLeft => Key::ArrowRight,
                            Key::ArrowRight => Key::ArrowLeft,
                            k => k,
                        };
                    }
                }
            });
        }
    }

    fn galley(&self, ui: &Ui, text: &str, colors: &[(Range<usize>, Color32)], f: &TextFormat) -> Arc<Galley> {
        if bidi::has_rtl(text) && !text.contains('\n') {
            return bidi::edit_galley(ui, text, colors, f);
        }
        let mut job = LayoutJob::default();
        job.wrap.max_width = f32::INFINITY;
        let mut at = 0;
        for (r, c) in colors {
            job.append(&text[at..r.start], 0.0, f.clone());
            job.append(&text[r.clone()], 0.0, TextFormat { color: *c, ..f.clone() });
            at = r.end;
        }
        job.append(&text[at..], 0.0, f.clone());
        ui.fonts_mut(|x| x.layout_job(job))
    }

    /// The text field itself, shared by the cell and the formula bar.
    pub fn text_field(&mut self, ui: &mut Ui, bar: bool, f: TextFormat, width: f32) -> Option<egui::Response> {
        let id = egui::Id::new(if bar { "bar-editor" } else { "cell-editor" });
        let mut e = self.edit.take()?;
        let colors: Vec<_> = e.refs().into_iter().map(|(r, _, _, c)| (r, c)).collect();
        let mine = e.in_bar == bar;
        if mine {
            if let Some(c) = e.want.take() {
                let mut st = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                st.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(c))));
                st.store(ui.ctx(), id);
            }
        }
        let mut text = std::mem::take(&mut e.text);
        let before = text.clone();
        let out = {
            let app = &*self;
            let mut lay = |ui: &Ui, t: &dyn egui::TextBuffer, _: f32| {
                // Colours were computed for the text before this frame's keystrokes.
                let c = if t.as_str() == before { &colors[..] } else { &[] };
                app.galley(ui, t.as_str(), c, &f)
            };
            TextEdit::multiline(&mut text)
                .id(id)
                .desired_rows(1)
                .desired_width(width)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .lock_focus(true)
                .font(f.font_id.clone())
                .layouter(&mut lay)
                .show(ui)
        };
        let resp = out.response.response.clone();
        let changed = text != before;
        e.text = text;
        if mine {
            if let Some(r) = out.cursor_range {
                let n = e.text.chars().count();
                let mut at = r.primary.index.0.min(n);
                if resp.is_pointer_button_down_on() && bidi::has_rtl(&e.text) {
                    if let Some(p) = ui.ctx().pointer_interact_pos() {
                        at = bidi::caret_at(&out.galley, p.x - out.galley_pos.x).min(n);
                        e.want = Some(at);
                    }
                } else if r.primary.index.0 > n {
                    e.want = Some(n);
                }
                if at != e.caret || changed {
                    if e.point.is_some_and(|p| p.1 != at) || changed {
                        e.point = None;
                    }
                    if changed {
                        e.ac = 0;
                        e.ac_moved = false;
                        e.ac_closed = false;
                    }
                }
                e.caret = at;
            }
            // Asking again each frame would restart the desktop's input method each time, which delays keys.
            if !resp.has_focus() {
                resp.request_focus();
            }
        } else if resp.gained_focus() || resp.clicked() || resp.is_pointer_button_down_on() {
            e.in_bar = bar;
            e.quick = false;
            e.want = None;
        }
        self.edit = Some(e);
        Some(resp)
    }
}

pub fn cell_editor(app: &mut App, ui: &mut Ui, g: &Geo) {
    let Some(e) = &app.edit else { return };
    let ctx = ui.ctx().clone();
    let pal = app.pal();
    if app.doc.sheet() != e.sheet {
        app.edit.as_mut().unwrap().in_bar = true;
        assist(app, &ctx, pos2(g.cells.left() + 80.0, g.cells.top() - 14.0));
        return;
    }
    let (row, col) = (e.row, e.col);
    let m = app.doc.ws(e.sheet).merged_cell_containing(row, col);
    let b = m.map_or([row, col, row, col], |m| [m.row, m.column, m.last_row(), m.last_column()]);
    let rect = g.rect(&app.grid.rows, &app.grid.cols, b);
    let st = app.doc.style_of(e.sheet, row, col);
    let family = app.fonts.family(&ctx, &st.font.name, st.font.b, st.font.i);
    let size = (st.font.sz as f32 * app.zoom * 4.0 / 3.0).max(9.0);
    let fmt = TextFormat { font_id: FontId::new(size, family), color: pal.text, ..Default::default() };
    let text = &app.edit.as_ref().unwrap().text;
    let galley = app.galley(ui, text, &[], &fmt);
    let need = galley.size() + vec2(10.0, 2.0);
    let rtl = if text.is_empty() { false } else { bidi::is_rtl(text) };
    let w = need.x.max(rect.width() + 1.0);
    let h = need.y.max(rect.height() + 1.0);
    // Grow away from the edge the text starts at, but stay on screen.
    let (l, r) = if rtl {
        let l = (rect.right() - w).max(g.cells.left());
        (l, (l + w).min(g.cells.right()).max(rect.right()))
    } else {
        let r = (rect.left() + w).min(g.cells.right().max(rect.left() + 40.0));
        ((r - w).max(g.cells.left()).min(rect.left()), r)
    };
    let area = Rect::from_min_max(pos2(l, rect.top()), pos2(r, rect.top() + h));
    if !area.intersects(g.cells) {
        assist(app, &ctx, g.cells.left_top());
        return;
    }
    let clip = ui.clip_rect().intersect(g.cells.expand(2.0));
    let p = ui.painter().with_clip_rect(clip);
    p.add(egui::Shadow { offset: [0, 2], blur: 10, spread: 0, color: Color32::from_black_alpha(40) }.as_shape(area, 2.0));
    p.rect(area, 0.0, pal.cell, Stroke::new(2.0, pal.accent), StrokeKind::Outside);
    let vpad = ((h - galley.size().y) / 2.0).max(0.0);
    let gw = galley.size().x;
    let inner = area.shrink2(vec2(4.0, 0.0));
    let left = if rtl { (inner.right() - gw - 1.0).max(inner.left()) } else { inner.left() };
    let inner = Rect::from_min_max(pos2(left, area.top() + vpad), pos2(inner.right() + 2.0, area.bottom()));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    child.set_clip_rect(clip.intersect(area));
    app.text_field(&mut child, false, fmt, inner.width());
    assist(app, &ctx, area.left_bottom() + vec2(0.0, 5.0));
}

/// The completion list, or the signature of the function being typed.
fn assist(app: &mut App, ctx: &Context, at: egui::Pos2) {
    let list = app.completions();
    let pal = app.pal();
    let Some(e) = &app.edit else { return };
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(5.0);
    let mut pick = None;
    if !list.is_empty() {
        let sel = e.ac.min(list.len() - 1);
        egui::Area::new("complete".into()).order(egui::Order::Foreground).fixed_pos(at).constrain(true).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for (i, n) in list.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(330.0, 24.0), egui::Sense::click());
                    if i == sel || resp.hovered() {
                        ui.painter().rect_filled(r, 5.0, if i == sel { pal.accent_soft } else { pal.hover });
                    }
                    let y = r.center().y;
                    ui.painter().text(pos2(r.left() + 8.0, y), egui::Align2::LEFT_CENTER, n, FontId::new(12.5, crate::theme::semibold()), pal.text);
                    if let Some(h) = help(n) {
                        ui.painter().with_clip_rect(r).text(pos2(r.left() + 118.0, y), egui::Align2::LEFT_CENTER, h.2, FontId::proportional(11.5), pal.weak);
                    }
                    if resp.clicked() {
                        pick = Some(n.clone());
                    }
                }
            });
        });
    } else if let Some((name, arg)) = e.is_formula().then(|| enclosing_call(&e.text, byte(&e.text, e.caret))).flatten() {
        if let Some(h) = help(&name) {
            egui::Area::new("signature".into()).order(egui::Order::Foreground).fixed_pos(at).constrain(true).interactable(false).show(ctx, |ui| {
                frame.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let args: Vec<&str> = h.1.split(", ").filter(|a| !a.is_empty()).collect();
                        let now = if args.last() == Some(&"…") && arg >= args.len() - 1 { args.len() - 1 } else { arg };
                        ui.label(egui::RichText::new(format!("{name}(")).family(crate::theme::semibold()));
                        for (i, a) in args.iter().enumerate() {
                            if i > 0 {
                                ui.label(", ");
                            }
                            let t = egui::RichText::new(*a);
                            ui.label(if i == now { t.family(crate::theme::semibold()).color(pal.accent) } else { t.color(pal.weak) });
                        }
                        ui.label(egui::RichText::new(")").family(crate::theme::semibold()));
                    });
                });
            });
        }
    }
    if let Some(n) = pick {
        app.accept(&n);
    }
}
