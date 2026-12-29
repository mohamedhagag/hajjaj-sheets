//! A workbook: the calculation model, its file, and grouped undo.

use std::collections::{BTreeSet, HashMap};
use std::io::Cursor;
use std::path::{Path, PathBuf};

use ironcalc_base::cell::CellValue;
use ironcalc_base::expressions::types::Area;
use ironcalc_base::types::{
    Cell, CellType, FontScheme, Link, SheetState, Style, Worksheet,
};
use ironcalc_base::{ClipboardData, Model, UserModel};
use serde::{Deserialize, Serialize};

use crate::carry::{AutoFilter, Carry};

pub const MAX_ROW: i32 = 1_048_576;
pub const MAX_COL: i32 = 16_384;
/// The engine's internal pixels per point / per character, converted to Excel's at 100 %.
pub const ROW_PX: f64 = (4.0 / 3.0) / ironcalc_base::ROW_HEIGHT_FACTOR;
pub const COL_PX: f64 = 7.0 / ironcalc_base::COLUMN_WIDTH_FACTOR;

pub type Res<T = ()> = Result<T, String>;
type M = UserModel<'static>;

/// Mirror of the engine's clipboard cell, whose fields are private.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ClipCell {
    pub text: String,
    pub is_spill: bool,
    pub style: Style,
    #[serde(default)]
    pub link: Option<Link>,
}

#[derive(Clone)]
pub struct Clip {
    pub text: String,
    pub sheet_id: u32,
    pub range: [i32; 4],
    pub cut: bool,
    pub cells: HashMap<(i32, i32), ClipCell>,
    pub merges: Vec<[i32; 4]>,
    /// Displayed values, for "paste values"
    pub values: HashMap<(i32, i32), String>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum PasteKind {
    All,
    Values,
    Formats,
    Transpose,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Series {
    Linear,
    Growth,
    Weekday,
    Month,
    Year,
}

impl Series {
    fn next(self, start: f64, prev: f64, step: f64, i: i32) -> f64 {
        use chrono::{Datelike, Duration, Months, NaiveDate};
        let epoch = NaiveDate::from_ymd_opt(1899, 12, 30).unwrap();
        let months = |n: i64| {
            let d = epoch + Duration::days(start as i64);
            let d = if n >= 0 { d.checked_add_months(Months::new(n as u32)) } else { d.checked_sub_months(Months::new(-n as u32)) };
            d.map_or(prev, |d| (d - epoch).num_days() as f64 + start.fract())
        };
        match self {
            Series::Linear => start + step * i as f64,
            Series::Growth => prev * step,
            Series::Month => months(step as i64 * i as i64),
            Series::Year => months(step as i64 * 12 * i as i64),
            Series::Weekday => {
                let mut d = epoch + Duration::days(prev as i64);
                let mut left = step.abs().max(1.0) as i64;
                while left > 0 {
                    d += Duration::days(if step < 0.0 { -1 } else { 1 });
                    if d.weekday().number_from_monday() < 6 {
                        left -= 1;
                    }
                }
                (d - epoch).num_days() as f64
            }
        }
    }
}

struct Step {
    calls: usize,
    filters: HashMap<u32, AutoFilter>,
    /// Where the user was, so undo can take them back there.
    at: (u32, [i32; 4]),
}

pub struct Doc {
    pub m: M,
    pub path: Option<PathBuf>,
    pub name: String,
    /// Bumped on every change; caches key off it.
    pub rev: u64,
    saved_rev: u64,
    undo: Vec<Step>,
    redo: Vec<Step>,
    pub carry: Carry,
    /// Keyed by the engine's stable sheet id.
    pub filters: HashMap<u32, AutoFilter>,
    /// Sheets shown right to left (column A on the right), by sheet id.
    pub rtl: BTreeSet<u32>,
    /// The user accepted that `carry.lost` will not be written back.
    pub loss_accepted: bool,
    /// Whether `path` can be overwritten in the format it was opened in.
    pub native: bool,
}

pub struct Tx<'a> {
    pub m: &'a mut M,
    calls: usize,
    touched_values: bool,
}

impl Tx<'_> {
    /// Runs one engine call that records exactly one history entry.
    pub fn op(&mut self, f: impl FnOnce(&mut M) -> Res) -> Res {
        f(self.m)?;
        self.calls += 1;
        self.touched_values = true;
        Ok(())
    }
    /// Same, for calls that cannot change any computed value.
    pub fn style(&mut self, f: impl FnOnce(&mut M) -> Res) -> Res {
        f(self.m)?;
        self.calls += 1;
        Ok(())
    }
}

pub fn area(sheet: u32, r: [i32; 4]) -> Area {
    Area { sheet, row: r[0], column: r[1], width: r[3] - r[1] + 1, height: r[2] - r[0] + 1 }
}

fn timezone() -> &'static str {
    static TZ: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TZ.get_or_init(find_timezone)
}

fn find_timezone() -> String {
    std::env::var("TZ")
        .ok()
        .or_else(|| {
            std::fs::read_link("/etc/localtime").ok().and_then(|p| {
                p.to_string_lossy().split_once("zoneinfo/").map(|(_, z)| z.to_string())
            })
        })
        .filter(|z| ironcalc_base::get_all_timezones().iter().any(|t| *t == z.as_str()))
        .unwrap_or_else(|| "UTC".into())
}

fn blank_model() -> Res<Model<'static>> {
    let mut m = Model::new_empty("Book1", "en", timezone(), "en")?;
    // Same default font as Excel, instead of the engine's Inter 12.
    for f in &mut m.workbook.styles.fonts {
        f.name = "Calibri".into();
        f.sz = 11;
        f.scheme = FontScheme::None;
    }
    Ok(m)
}

impl Doc {
    pub fn blank() -> Doc {
        let m = blank_model().expect("a blank workbook always builds");
        Doc::wrap(m, None, "Book1".into(), Carry::default(), true)
    }

    fn wrap(m: Model<'static>, path: Option<PathBuf>, name: String, carry: Carry, native: bool) -> Doc {
        let filters = m
            .workbook
            .worksheets
            .iter()
            .filter_map(|w| Some((w.sheet_id, carry.filters.get(&w.name)?.clone())))
            .collect();
        let rtl = m
            .workbook
            .worksheets
            .iter()
            .filter(|w| carry.rtl.contains(&w.name))
            .map(|w| w.sheet_id)
            .collect();
        Doc {
            rtl,
            m: UserModel::from_model(m),
            path,
            name,
            rev: 1,
            saved_rev: 1,
            undo: vec![],
            redo: vec![],
            carry,
            filters,
            loss_accepted: false,
            native,
        }
    }

    pub fn open(path: &Path) -> Res<Doc> {
        caught(|| Doc::read(path)).map_err(|e| format!("This file could not be opened: {e}"))
    }

    fn read(path: &Path) -> Res<Doc> {
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        match ext.as_str() {
            "csv" | "tsv" | "txt" => {
                let m = load_csv(&bytes, &ext, &stem)?;
                let mut d = Doc::wrap(m, Some(path.into()), stem, Carry::default(), false);
                d.m.evaluate();
                Ok(d)
            }
            "xls" | "xlsb" | "ods" => {
                let m = load_legacy(path)?;
                let mut c = Carry::default();
                c.lost.push("formatting (this format opens with values and formulas only)".into());
                Ok(Doc::wrap(m, None, stem, c, false))
            }
            _ => {
                not_xlsx(&bytes)?;
                let carry = Carry::collect(&bytes);
                let wb = ironcalc::import::load_from_xlsx_bytes(&bytes, &stem, "en", timezone())
                    .map_err(|e| e.to_string())?;
                let mut m = Model::from_workbook(wb, "en")?;
                m.evaluate();
                let native = ext == "xlsx";
                Ok(Doc::wrap(m, Some(path.into()), stem, carry, native))
            }
        }
    }

    /// Treats the current state as pristine: nothing to undo, nothing to save.
    pub fn settled(&mut self) {
        self.undo.clear();
        self.saved_rev = self.rev;
    }

    pub fn dirty(&self) -> bool {
        self.rev != self.saved_rev
    }

    pub fn to_xlsx(&self) -> Res<Vec<u8>> {
        caught(|| self.write_xlsx()).map_err(|e| format!("Could not write the workbook: {e}"))
    }

    fn write_xlsx(&self) -> Res<Vec<u8>> {
        let model = self.m.get_model();
        let out = ironcalc::export::save_xlsx_to_writer(model, Cursor::new(Vec::new()))
            .map_err(|e| e.to_string())?
            .into_inner();
        let names: Vec<String> =
            model.workbook.worksheets.iter().map(|w| w.name.clone()).collect();
        let filters = model
            .workbook
            .worksheets
            .iter()
            .filter_map(|w| Some((w.name.clone(), self.filters.get(&w.sheet_id)?.clone())))
            .collect();
        let rtl = model
            .workbook
            .worksheets
            .iter()
            .filter(|w| self.rtl.contains(&w.sheet_id))
            .map(|w| w.name.clone())
            .collect();
        self.carry.apply(out, &names, &filters, &rtl)
    }

    pub fn save(&mut self, path: &Path) -> Res {
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let data = match ext.as_str() {
            "csv" => self.to_csv(b',')?,
            "tsv" | "txt" => self.to_csv(b'\t')?,
            _ => self.to_xlsx()?,
        };
        // Write beside the target, then swap: a crash never leaves half a file.
        let tmp = path.with_extension(format!("{ext}.saving"));
        std::fs::write(&tmp, data).map_err(|e| format!("Could not save: {e}"))?;
        if let Ok(meta) = std::fs::metadata(path) {
            let _ = std::fs::set_permissions(&tmp, meta.permissions());
        }
        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("Could not save: {e}")
        })?;
        self.path = Some(path.into());
        self.name = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
        self.native = ext == "xlsx";
        self.saved_rev = self.rev;
        Ok(())
    }

    fn to_csv(&self, sep: u8) -> Res<Vec<u8>> {
        let s = self.sheet();
        let [_, _, r2, c2] = self.used(s);
        let mut w = csv::WriterBuilder::new().delimiter(sep).from_writer(vec![]);
        if !self.ws(s).sheet_data.is_empty() {
            for r in 1..=r2 {
                let rec: Vec<String> = (1..=c2).map(|c| self.text(s, r, c)).collect();
                w.write_record(rec).map_err(|e| e.to_string())?;
            }
        }
        w.into_inner().map_err(|e| e.to_string())
    }

    // ---------------------------------------------------------------- reading

    pub fn sheet(&self) -> u32 {
        self.m.get_selected_sheet()
    }
    pub fn ws(&self, s: u32) -> &Worksheet {
        let w = &self.m.get_model().workbook.worksheets;
        &w[(s as usize).min(w.len() - 1)]
    }
    pub fn sheet_count(&self) -> u32 {
        self.m.get_model().workbook.worksheets.len() as u32
    }
    pub fn visible(&self, s: u32) -> bool {
        self.ws(s).state == SheetState::Visible
    }
    pub fn text(&self, s: u32, r: i32, c: i32) -> String {
        if let CellValue::Number(n) = self.value(s, r, c) {
            if n.fract() != 0.0 {
                let fmt = self.style_of(s, r, c).num_fmt;
                if !fmt.eq_ignore_ascii_case("general") {
                    return show_number(n, &fmt).text;
                }
            }
        }
        self.m.get_formatted_cell_value(s, r, c).unwrap_or_default()
    }
    /// What the formula bar shows. Dates come back as dates, not serial numbers.
    pub fn content(&self, s: u32, r: i32, c: i32) -> String {
        self.m.get_cell_content(s, r, c).unwrap_or_default()
    }
    pub fn value(&self, s: u32, r: i32, c: i32) -> CellValue {
        self.m.get_model().get_cell_value_by_index(s, r, c).unwrap_or(CellValue::None)
    }
    pub fn kind(&self, s: u32, r: i32, c: i32) -> CellType {
        self.m.get_cell_type(s, r, c).unwrap_or(CellType::Number)
    }
    pub fn is_empty(&self, s: u32, r: i32, c: i32) -> bool {
        match self.ws(s).sheet_data.cell(r, c) {
            None => true,
            Some(c) => matches!(*c, Cell::EmptyCell { .. }),
        }
    }
    /// `[min_row, min_col, max_row, max_col]` of the cells that exist.
    pub fn used(&self, s: u32) -> [i32; 4] {
        let d = self.ws(s).dimension();
        [d.min_row, d.min_column, d.max_row, d.max_column]
    }
    /// Shrinks whole-row/column selections to the part that holds data.
    pub fn clamp(&self, s: u32, r: [i32; 4]) -> [i32; 4] {
        let u = self.used(s);
        [r[0], r[1], r[2].min(u[2].max(r[0])), r[3].min(u[3].max(r[1]))]
    }

    pub fn clamp_if_full(&self, s: u32, r: [i32; 4]) -> [i32; 4] {
        if r[2] - r[0] + 1 == MAX_ROW || r[3] - r[1] + 1 == MAX_COL { self.clamp(s, r) } else { r }
    }

    /// The block of filled cells around a cell, like Ctrl+A in Excel.
    pub fn region(&self, s: u32, r: i32, c: i32) -> [i32; 4] {
        let u = self.used(s);
        let mut b = [r, c, r, c];
        let filled = |r1: i32, c1: i32, r2: i32, c2: i32| {
            (r1.max(1)..=r2.min(u[2]))
                .any(|r| (c1.max(1)..=c2.min(u[3])).any(|c| !self.is_empty(s, r, c)))
        };
        loop {
            let old = b;
            if b[0] > 1 && filled(b[0] - 1, b[1] - 1, b[0] - 1, b[3] + 1) {
                b[0] -= 1;
            }
            if filled(b[2] + 1, b[1] - 1, b[2] + 1, b[3] + 1) {
                b[2] += 1;
            }
            if b[1] > 1 && filled(b[0] - 1, b[1] - 1, b[2] + 1, b[1] - 1) {
                b[1] -= 1;
            }
            if filled(b[0] - 1, b[3] + 1, b[2] + 1, b[3] + 1) {
                b[3] += 1;
            }
            if b == old {
                return b;
            }
        }
    }

    // ---------------------------------------------------------------- editing

    /// Runs several engine calls as one undoable action and recalculates once.
    pub fn tx(&mut self, f: impl FnOnce(&mut Tx) -> Res) -> Res {
        let filters = self.filters.clone();
        self.tx_with(filters, f)
    }

    /// `before` is the filter state to restore on undo.
    pub fn tx_with(
        &mut self,
        before: HashMap<u32, AutoFilter>,
        f: impl FnOnce(&mut Tx) -> Res,
    ) -> Res {
        let v = self.m.get_selected_view();
        self.m.pause_evaluation();
        let mut t = Tx { m: &mut self.m, calls: 0, touched_values: false };
        let r = f(&mut t);
        let (calls, values) = (t.calls, t.touched_values);
        if r.is_err() {
            for _ in 0..calls {
                let _ = self.m.undo();
            }
        }
        self.m.resume_evaluation();
        if values {
            self.m.evaluate();
        }
        // We are not collaborative: drop the engine's outgoing sync queue.
        self.m.flush_send_queue();
        self.rev += 1;
        if r.is_ok() && calls > 0 {
            self.undo.push(Step { calls, filters: before, at: (v.sheet, v.range) });
            self.redo.clear();
        }
        r
    }

    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }
    /// Folds every step recorded since `depth` into one.
    pub fn join_since(&mut self, depth: usize) {
        while self.undo.len() > depth + 1 {
            let last = self.undo.pop().unwrap();
            self.undo.last_mut().unwrap().calls += last.calls;
        }
    }
    pub fn toggle_rtl(&mut self, s: u32) {
        let id = self.ws(s).sheet_id;
        if !self.rtl.remove(&id) {
            self.rtl.insert(id);
        }
        self.rev += 1;
    }

    /// Inserts or deletes cells by sliding the ones below (or beside) them.
    pub fn slide(&mut self, s: u32, r: [i32; 4], down: bool, insert: bool) -> Res {
        let u = self.used(s);
        let (h, w) = (r[2] - r[0] + 1, r[3] - r[1] + 1);
        let depth = self.undo_depth();
        let block = match (down, insert) {
            (true, true) => [r[0], r[1], u[2], r[3]],
            (false, true) => [r[0], r[1], r[2], u[3]],
            (true, false) => [r[2] + 1, r[1], u[2], r[3]],
            (false, false) => [r[0], r[3] + 1, r[2], u[3]],
        };
        if !insert {
            self.tx(|t| t.op(|m| m.range_clear_all(&area(s, r))))?;
        }
        if block[0] <= block[2] && block[1] <= block[3] {
            let clip = self.copy(s, block, true);
            let to = match (down, insert) {
                (true, true) => [r[0] + h, r[1]],
                (false, true) => [r[0], r[1] + w],
                _ => [r[0], r[1]],
            };
            self.paste(&clip, s, [to[0], to[1], to[0], to[1]], PasteKind::All)?;
        }
        self.join_since(depth);
        Ok(())
    }

    /// Splits text cells of one column into the columns to their right.
    pub fn split_text(&mut self, s: u32, r: [i32; 4], sep: &str, merge_repeats: bool) -> Res {
        if r[1] != r[3] {
            return Err("Select cells in a single column to split".into());
        }
        let r = self.clamp(s, r);
        let mut out = HashMap::new();
        for row in r[0]..=r[2] {
            let text = self.text(s, row, r[1]);
            let parts: Vec<&str> =
                text.split(sep).map(str::trim).filter(|p| !merge_repeats || !p.is_empty()).collect();
            if parts.len() < 2 {
                continue;
            }
            for (i, p) in parts.iter().enumerate() {
                let c = r[1] + i as i32;
                if c > MAX_COL {
                    return Err("There isn't enough room to split into columns here".into());
                }
                let style = self.style_of(s, row, c);
                out.insert((row, c), ClipCell { text: p.to_string(), is_spill: false, style, link: None });
            }
        }
        if out.is_empty() {
            return Err("None of the selected cells contain that separator".into());
        }
        self.tx(|t| Self::write_cells(t, s, out))
    }

    /// Fills a range with a series that starts from its first cell(s).
    pub fn series(&mut self, s: u32, r: [i32; 4], kind: Series, step: f64, stop: Option<f64>) -> Res {
        let down = r[2] - r[0] >= r[3] - r[1];
        let r = if r[2] - r[0] + 1 == MAX_ROW || r[3] - r[1] + 1 == MAX_COL { self.clamp(s, r) } else { r };
        let mut out = HashMap::new();
        for lane in if down { r[1]..=r[3] } else { r[0]..=r[2] } {
            let at = |i: i32| if down { (r[0] + i, lane) } else { (lane, r[1] + i) };
            let first = at(0);
            let CellValue::Number(start) = self.value(s, first.0, first.1) else {
                return Err("Type the first number or date of the series in the first cell".into());
            };
            let proto = self.style_of(s, first.0, first.1);
            let mut v = start;
            for i in 1..if down { r[2] - r[0] + 1 } else { r[3] - r[1] + 1 } {
                v = kind.next(start, v, step, i);
                if stop.is_some_and(|x| if step < 0.0 { v < x } else { v > x }) {
                    break;
                }
                let v = ironcalc_base::number_format::to_excel_precision_str(v);
                out.insert(at(i), ClipCell { text: v, is_spill: false, style: proto.clone(), link: None });
            }
        }
        self.tx(|t| Self::write_cells(t, s, out))
    }

    pub fn remove_duplicates(&mut self, s: u32, r: [i32; 4], header: bool) -> Res<usize> {
        let r = self.clamp(s, r);
        let first = r[0] + header as i32;
        let mut seen = std::collections::HashSet::new();
        let (mut out, mut at, mut removed) = (HashMap::new(), first, 0);
        for row in first..=r[2] {
            let key: Vec<String> = (r[1]..=r[3]).map(|c| self.text(s, row, c).to_lowercase()).collect();
            if !seen.insert(key) {
                removed += 1;
                continue;
            }
            if at != row {
                for c in r[1]..=r[3] {
                    let mut cell = self.cell(s, row, c);
                    cell.text = self.shift(&cell.text, s, (row, c), s, (at, c));
                    out.insert((at, c), cell);
                }
            }
            at += 1;
        }
        if removed > 0 {
            let tail = area(s, [at, r[1], r[2], r[3]]);
            self.tx(|t| {
                Self::write_cells(t, s, out)?;
                t.op(|m| m.range_clear_contents(&tail))
            })?;
        }
        Ok(removed)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Undoes (or redoes) one action; returns the sheet and range it concerned.
    pub fn step(&mut self, back: bool) -> Option<(u32, [i32; 4])> {
        let mut s = if back { self.undo.pop() } else { self.redo.pop() }?;
        self.m.pause_evaluation();
        for _ in 0..s.calls {
            let _ = if back { self.m.undo() } else { self.m.redo() };
        }
        self.m.resume_evaluation();
        self.m.evaluate();
        self.m.flush_send_queue();
        self.rev += 1;
        std::mem::swap(&mut s.filters, &mut self.filters);
        let at = s.at;
        if back { self.redo.push(s) } else { self.undo.push(s) }
        Some((at.0.min(self.sheet_count() - 1), at.1))
    }

    pub fn set(&mut self, s: u32, r: i32, c: i32, text: &str) -> Res {
        self.tx(|t| t.op(|m| m.set_user_input(s, r, c, text)))
    }

    pub fn style(&mut self, s: u32, r: [i32; 4], path: &str, value: &str) -> Res {
        self.styles(s, r, &[(path, value)])
    }
    pub fn styles(&mut self, s: u32, r: [i32; 4], kv: &[(&str, &str)]) -> Res {
        self.tx(|t| {
            for (k, v) in kv {
                t.style(|m| m.update_range_style(&area(s, r), k, v))?;
            }
            Ok(())
        })
    }

    pub fn style_of(&self, s: u32, r: i32, c: i32) -> Style {
        self.m.get_model().get_style_for_cell(s, r, c).unwrap_or_default()
    }

    /// Writes any set of cells as a single step. Texts are taken literally: formula
    /// references are not shifted.
    pub fn write_cells(t: &mut Tx, s: u32, cells: HashMap<(i32, i32), ClipCell>) -> Res {
        // The engine clears its paste *area* before writing but accepts data outside it,
        // so a one-cell area turns paste into a sparse batch write.
        let Some(&(r0, c0)) = cells.keys().min() else { return Ok(()) };
        let mut rows: HashMap<i32, HashMap<i32, ClipCell>> = HashMap::new();
        for ((r, c), v) in cells {
            rows.entry(r).or_default().insert(c, v);
        }
        let json = serde_json::to_vec(&rows).map_err(|e| e.to_string())?;
        let data: ClipboardData = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
        t.m.set_selected_sheet(s)?;
        t.m.set_selected_cell(r0, c0)?;
        t.op(|m| m.paste_from_clipboard(s, (r0, c0, r0, c0), &data, false))
    }

    pub fn cell(&self, s: u32, r: i32, c: i32) -> ClipCell {
        ClipCell {
            text: self.content(s, r, c),
            is_spill: matches!(self.ws(s).sheet_data.cell(r, c).as_deref(), Some(Cell::SpillCell { .. })),
            style: self.style_of(s, r, c),
            link: self.m.get_cell_link(s, r, c).ok().flatten(),
        }
    }

    /// Changes something in the style of every cell of a range that the engine's
    /// `update_range_style` has no path for (e.g. the font name).
    pub fn restyle(&mut self, s: u32, r: [i32; 4], f: impl Fn(&mut Style)) -> Res {
        let r = self.clamp(s, r);
        let styles: Vec<Vec<Style>> = (r[0]..=r[2])
            .map(|row| {
                (r[1]..=r[3])
                    .map(|c| {
                        let mut st = self.style_of(s, row, c);
                        f(&mut st);
                        st
                    })
                    .collect()
            })
            .collect();
        self.tx(|t| {
            t.m.set_selected_sheet(s)?;
            t.m.set_selected_cell(r[0], r[1])?;
            t.m.set_selected_range(r[0], r[1], r[2], r[3])?;
            t.style(|m| m.on_paste_styles(&styles))
        })
    }

    // -------------------------------------------------------------- clipboard

    pub fn copy(&self, s: u32, r: [i32; 4], cut: bool) -> Clip {
        let r = self.clamp(s, r);
        let (mut cells, mut values) = (HashMap::new(), HashMap::new());
        let mut lines = Vec::new();
        for row in r[0]..=r[2] {
            if !cut && r[0] != r[2] && self.ws(s).is_row_hidden(row).unwrap_or(false) && self.filters.contains_key(&self.ws(s).sheet_id) {
                continue; // like Excel, copying a filtered list copies what is visible
            }
            let mut line = Vec::new();
            let out = r[0] + lines.len() as i32;
            for c in r[1]..=r[3] {
                let text = self.text(s, row, c);
                values.insert((out, c), match self.value(s, row, c) {
                    CellValue::Number(n) => n.to_string(),
                    CellValue::String(t) if !t.is_empty() && self.kind(s, row, c) == CellType::Text => format!("'{t}"),
                    _ => text.clone(),
                });
                let mut cell = self.cell(s, row, c);
                if out != row {
                    cell.text = self.shift(&cell.text, s, (row, c), s, (out, c));
                }
                cells.insert((out, c), cell);
                line.push(if text.contains(['\t', '\n', '"']) {
                    format!("\"{}\"", text.replace('"', "\"\""))
                } else {
                    text
                });
            }
            lines.push(line.join("\t"));
        }
        let merges = self
            .ws(s)
            .merged_cells
            .iter()
            .map(|m| [m.row, m.column, m.last_row(), m.last_column()])
            .filter(|m| m[0] >= r[0] && m[1] >= r[1] && m[2] <= r[2] && m[3] <= r[3])
            .collect();
        Clip {
            text: lines.join("\n"),
            sheet_id: self.ws(s).sheet_id,
            range: [r[0], r[1], r[0] + lines.len().max(1) as i32 - 1, r[3]],
            cut,
            cells,
            merges,
            values,
        }
    }

    /// A formula as it reads after being copied elsewhere.
    fn shift(&self, text: &str, s: u32, from: (i32, i32), s2: u32, to: (i32, i32)) -> String {
        if !text.starts_with('=') || (from == to && s == s2) {
            return text.to_string();
        }
        shift_formula(text, to.0 - from.0, to.1 - from.1)
    }

    pub fn paste(&mut self, clip: &Clip, s: u32, sel: [i32; 4], kind: PasteKind) -> Res<[i32; 4]> {
        let [r1, c1, r2, c2] = clip.range;
        let (mut h, mut w) = (r2 - r1 + 1, c2 - c1 + 1);
        let src = self.index_of(clip.sheet_id);
        if clip.cut && kind == PasteKind::All {
            let src = src.ok_or("The sheet you cut from no longer exists")?;
            let mut rows: HashMap<i32, HashMap<i32, ClipCell>> = HashMap::new();
            for (&(r, c), v) in &clip.cells {
                rows.entry(r).or_default().insert(c, v.clone());
            }
            let json = serde_json::to_vec(&rows).map_err(|e| e.to_string())?;
            let data: ClipboardData = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
            self.tx(|t| {
                t.m.set_selected_sheet(s)?;
                t.m.set_selected_cell(sel[0], sel[1])?;
                t.op(|m| m.paste_from_clipboard(src, (r1, c1, r2, c2), &data, true))
            })?;
            return Ok([sel[0], sel[1], sel[0] + h - 1, sel[1] + w - 1]);
        }
        let transpose = kind == PasteKind::Transpose;
        if transpose {
            (h, w) = (w, h);
        }
        // Repeat the block when the selection is a whole multiple of it.
        let bound = self.clamp(s, sel);
        let (sh, sw) = (sel[2] - sel[0] + 1, sel[3] - sel[1] + 1);
        let sh = if sh == MAX_ROW { bound[2] - bound[0] + 1 } else { sh };
        let sw = if sw == MAX_COL { bound[3] - bound[1] + 1 } else { sw };
        let (nh, nw) = if sh >= h && sw >= w && sh % h == 0 && sw % w == 0 { (sh / h, sw / w) } else { (1, 1) };
        let end = [sel[0] + nh * h - 1, sel[1] + nw * w - 1];
        if end[0] > MAX_ROW || end[1] > MAX_COL {
            return Err("There isn't enough room to paste here".into());
        }
        let mut out = HashMap::new();
        for i in 0..nh {
            for j in 0..nw {
                for (&(r, c), v) in &clip.cells {
                    let (dr, dc) = if transpose { (c - c1, r - r1) } else { (r - r1, c - c1) };
                    let to = (sel[0] + i * h + dr, sel[1] + j * w + dc);
                    let cell = match kind {
                        PasteKind::All | PasteKind::Transpose => {
                            if v.is_spill && clip.cells.len() == 1 {
                                ClipCell { text: clip.values[&(r, c)].clone(), is_spill: false, ..v.clone() }
                            } else {
                                let text = self.shift(&v.text, src.unwrap_or(s), (r, c), s, to);
                                ClipCell { text, ..v.clone() }
                            }
                        }
                        PasteKind::Values => ClipCell {
                            text: clip.values.get(&(r, c)).cloned().unwrap_or_default(),
                            is_spill: false,
                            style: self.style_of(s, to.0, to.1),
                            link: None,
                        },
                        PasteKind::Formats => ClipCell { style: v.style.clone(), ..self.cell(s, to.0, to.1) },
                    };
                    out.insert(to, cell);
                }
            }
        }
        let target = [sel[0], sel[1], end[0], end[1]];
        let hit: Vec<_> = self.ws(s).merged_cells.iter().copied().collect();
        let single = clip.cells.len() == 1 && nh * nw == 1;
        self.tx(|t| {
            if !single && kind != PasteKind::Values {
                let a = area(s, target);
                if hit.iter().any(|m| m.intersects(a.row, a.column, a.width, a.height)) {
                    t.op(|m| m.unmerge_cells(&a))?;
                }
            }
            Self::write_cells(t, s, out)?;
            if matches!(kind, PasteKind::All | PasteKind::Formats) {
                for i in 0..nh {
                    for j in 0..nw {
                        for m in &clip.merges {
                            let (dr, dc) = (sel[0] - r1 + i * h, sel[1] - c1 + j * w);
                            let a = area(s, [m[0] + dr, m[1] + dc, m[2] + dr, m[3] + dc]);
                            t.op(|m| m.merge_cells(&a))?;
                        }
                    }
                }
            }
            Ok(())
        })?;
        Ok(target)
    }

    pub fn paste_text(&mut self, s: u32, r: i32, c: i32, text: &str) -> Res<[i32; 4]> {
        let mut rd = csv::ReaderBuilder::new()
            .delimiter(b'\t')
            .has_headers(false)
            .flexible(true)
            .from_reader(text.trim_end_matches(['\n', '\r']).as_bytes());
        let rows: Vec<Vec<String>> =
            rd.records().flatten().map(|x| x.iter().map(String::from).collect()).collect();
        let w = rows.iter().map(Vec::len).max().unwrap_or(0) as i32;
        let h = rows.len() as i32;
        if h == 0 || w == 0 {
            return Ok([r, c, r, c]);
        }
        if r + h - 1 > MAX_ROW || c + w - 1 > MAX_COL {
            return Err("There isn't enough room to paste here".into());
        }
        let mut out = String::new();
        let mut wr = csv::WriterBuilder::new().delimiter(b'\t').from_writer(vec![]);
        for mut row in rows {
            row.resize(w as usize, String::new());
            wr.write_record(row).map_err(|e| e.to_string())?;
        }
        out.push_str(&String::from_utf8_lossy(&wr.into_inner().map_err(|e| e.to_string())?));
        let a = area(s, [r, c, r, c]);
        self.tx(|t| {
            t.m.set_selected_sheet(s)?;
            t.m.set_selected_cell(r, c)?;
            t.op(|m| m.paste_csv_string(&a, &out))
        })?;
        Ok([r, c, r + h - 1, c + w - 1])
    }

    pub fn index_of(&self, id: u32) -> Option<u32> {
        self.m.get_model().workbook.worksheets.iter().position(|w| w.sheet_id == id).map(|i| i as u32)
    }

    // ---------------------------------------------------------- sort & filter

    pub fn sort(&mut self, s: u32, r: [i32; 4], keys: &[(i32, bool)]) -> Res {
        let r = self.clamp(s, r);
        let a = area(s, r);
        if self.ws(s).merged_cells.iter().any(|m| m.intersects(a.row, a.column, a.width, a.height)) {
            return Err("Unmerge the cells in this range before sorting".into());
        }
        // Numbers, then text, then logicals, then errors; blanks always last.
        #[derive(PartialEq)]
        struct K(u8, f64, String);
        let key = |row: i32, c: i32| match (self.kind(s, row, c), self.value(s, row, c)) {
            (_, CellValue::None) => K(9, 0.0, String::new()),
            (_, CellValue::String(t)) if t.is_empty() => K(9, 0.0, String::new()),
            (CellType::ErrorValue, _) => K(3, 0.0, String::new()),
            (_, CellValue::Number(n)) => K(0, n, String::new()),
            (_, CellValue::String(t)) => K(1, 0.0, t.to_lowercase()),
            (_, CellValue::Boolean(b)) => K(2, b as u8 as f64, String::new()),
        };
        let mut rows: Vec<(i32, Vec<K>)> = (r[0]..=r[2])
            .map(|row| (row, keys.iter().map(|k| key(row, k.0)).collect()))
            .collect();
        rows.sort_by(|a, b| {
            for (i, (_, asc)) in keys.iter().enumerate() {
                let (x, y) = (&a.1[i], &b.1[i]);
                let o = (x.0 == 9).cmp(&(y.0 == 9));
                if o.is_ne() {
                    return o;
                }
                let o = x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)).then_with(|| x.2.cmp(&y.2));
                let o = if *asc { o } else { o.reverse() };
                if o.is_ne() {
                    return o;
                }
            }
            std::cmp::Ordering::Equal
        });
        if rows.iter().enumerate().all(|(i, x)| x.0 == r[0] + i as i32) {
            return Ok(());
        }
        if let Some(text) = self.sorted_text(s, r, rows.iter().map(|x| x.0)) {
            return self.tx(|t| {
                t.m.set_selected_sheet(s)?;
                t.m.set_selected_cell(r[0], r[1])?;
                t.op(|m| m.paste_csv_string(&area(s, [r[0], r[1], r[0], r[1]]), &text))
            });
        }
        let mut out = HashMap::new();
        for (i, (from, _)) in rows.iter().enumerate() {
            let to = r[0] + i as i32;
            if *from != to {
                for c in r[1]..=r[3] {
                    let mut cell = self.cell(s, *from, c);
                    cell.text = self.shift(&cell.text, s, (*from, c), s, (to, c));
                    out.insert((to, c), cell);
                }
            }
        }
        if out.is_empty() {
            return Ok(());
        }
        self.tx(|t| Self::write_cells(t, s, out))
    }

    /// The rows in a new order as one block of text, which the engine writes many times
    /// faster than styled cells. Only possible when every column has a single style and
    /// nothing carries a link (or would be given one).
    fn sorted_text(&self, s: u32, r: [i32; 4], order: impl Iterator<Item = i32>) -> Option<String> {
        let data = &self.ws(s).sheet_data;
        let style = |row, c| data.cell(row, c).map(|x| x.get_style());
        for c in r[1]..=r[3] {
            let first = style(r[0], c);
            if (r[0]..=r[2]).any(|row| style(row, c) != first) {
                return None;
            }
        }
        let mut w = csv::WriterBuilder::new().delimiter(b'\t').quote_style(csv::QuoteStyle::Always).from_writer(vec![]);
        let mut rec = Vec::with_capacity((r[3] - r[1] + 1) as usize);
        for (i, from) in order.enumerate() {
            rec.clear();
            for c in r[1]..=r[3] {
                let t = self.content(s, from, c);
                if t.contains("://") || t.contains("www.") || t.contains("mailto:") || t.contains('\r')
                    || matches!(data.cell(from, c).as_deref(), Some(Cell::SpillCell { .. }))
                    || (!t.is_empty() && self.m.get_cell_link(s, from, c).ok().flatten().is_some())
                {
                    return None;
                }
                rec.push(self.shift(&t, s, (from, c), s, (r[0] + i as i32, c)));
            }
            w.write_record(&rec).ok()?;
        }
        String::from_utf8(w.into_inner().ok()?).ok()
    }

    pub fn toggle_filter(&mut self, s: u32, r: [i32; 4]) -> Res {
        let id = self.ws(s).sheet_id;
        let before = self.filters.clone();
        if let Some(f) = self.filters.remove(&id) {
            return self.tx_with(before, |t| t.style(|m| m.set_rows_hidden(s, f.range[0], f.range[2], false)));
        }
        if r[0] == r[2] {
            return Err("Select a table with a header row and at least one row of data".into());
        }
        self.filters.insert(id, AutoFilter { range: r, ..Default::default() });
        self.tx_with(before, |t| t.style(|m| m.set_rows_hidden(s, r[0], r[0], false)))
    }

    /// Distinct displayed values of a filter column, in sheet order of first appearance.
    pub fn filter_values(&self, s: u32, col: i32) -> Vec<String> {
        let Some(f) = self.filters.get(&self.ws(s).sheet_id) else { return vec![] };
        let set: BTreeSet<String> =
            (f.range[0] + 1..=f.range[2]).map(|r| self.text(s, r, f.range[1] + col)).collect();
        let mut v: Vec<String> = set.into_iter().collect();
        v.sort_by(|a, b| match (num(a), num(b)) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            _ => a.to_lowercase().cmp(&b.to_lowercase()),
        });
        v
    }

    pub fn set_filter(&mut self, s: u32, col: i32, allowed: Option<BTreeSet<String>>) -> Res {
        let id = self.ws(s).sheet_id;
        let before = self.filters.clone();
        let Some(f) = self.filters.get_mut(&id) else { return Ok(()) };
        match allowed {
            Some(a) => f.allowed.insert(col, a),
            None => f.allowed.remove(&col),
        };
        self.reapply_filter(s, before)
    }

    pub fn reapply_filter(&mut self, s: u32, before: HashMap<u32, AutoFilter>) -> Res {
        let Some(f) = self.filters.get(&self.ws(s).sheet_id).cloned() else { return Ok(()) };
        let show = |r: i32| f.allowed.iter().all(|(c, set)| set.contains(&self.text(s, r, f.range[1] + c)));
        // Runs of rows that change together become one call each.
        let mut runs: Vec<(i32, i32, bool)> = vec![];
        for r in f.range[0] + 1..=f.range[2] {
            let hide = !show(r);
            match runs.last_mut() {
                Some(x) if x.2 == hide => x.1 = r,
                _ => runs.push((r, r, hide)),
            }
        }
        let r = self.tx_with(before.clone(), |t| {
            for (a, b, hide) in runs {
                t.style(|m| m.set_rows_hidden(s, a, b, hide))?;
            }
            Ok(())
        });
        if r.is_err() {
            self.filters = before;
        }
        r
    }

    // -------------------------------------------------------------- structure

    pub fn insert(&mut self, s: u32, rows: bool, at: i32, n: i32) -> Res {
        let before = self.filters.clone();
        let id = self.ws(s).sheet_id;
        self.tx_with(before, |t| {
            t.op(|m| if rows { m.insert_rows(s, at, n) } else { m.insert_columns(s, at, n) })
        })?;
        if let Some(f) = self.filters.get_mut(&id) {
            let (a, b) = if rows { (0, 2) } else { (1, 3) };
            if !rows && at > f.range[1] {
                let off = at - f.range[1];
                f.allowed = std::mem::take(&mut f.allowed)
                    .into_iter()
                    .map(|(k, v)| (if k >= off { k + n } else { k }, v))
                    .collect();
            }
            if at <= f.range[a] {
                f.range[a] += n;
            }
            if at <= f.range[b] {
                f.range[b] += n;
            }
        }
        Ok(())
    }

    pub fn delete(&mut self, s: u32, rows: bool, at: i32, n: i32) -> Res {
        let before = self.filters.clone();
        let id = self.ws(s).sheet_id;
        self.tx_with(before, |t| {
            t.op(|m| if rows { m.delete_rows(s, at, n) } else { m.delete_columns(s, at, n) })
        })?;
        if let Some(mut f) = self.filters.remove(&id) {
            let (a, b) = if rows { (0, 2) } else { (1, 3) };
            let last = at + n - 1;
            let header_gone = rows && (at..=last).contains(&f.range[a]);
            if !rows {
                let first = f.range[1];
                f.allowed = std::mem::take(&mut f.allowed)
                    .into_iter()
                    .filter(|(k, _)| !(at..=last).contains(&(first + k)))
                    .map(|(k, v)| {
                        let gone = (first + k - at).clamp(0, n);
                        let gone_before = (first - at).clamp(0, n);
                        (k - (gone - gone_before), v)
                    })
                    .collect();
            }
            let cut_a = (f.range[a] - at).clamp(0, n);
            let cut_b = (f.range[b] - at + 1).clamp(0, n);
            f.range[a] -= cut_a;
            f.range[b] -= cut_b;
            if !header_gone && f.range[b] >= f.range[a] {
                self.filters.insert(id, f);
            }
        }
        Ok(())
    }

    pub fn rename_sheet(&mut self, s: u32, name: &str) -> Res {
        let old = self.ws(s).name.clone();
        if old == name {
            return Ok(());
        }
        self.tx(|t| t.op(|m| m.rename_sheet(s, name)))?;
        self.carry.rename(&old, name);
        Ok(())
    }

    /// Applies a formula's result to empty/filled neighbours, Excel's Ctrl+D / Ctrl+R.
    pub fn fill(&mut self, s: u32, r: [i32; 4], down: bool) -> Res {
        let mut out = HashMap::new();
        let r = if r[2] - r[0] + 1 == MAX_ROW || r[3] - r[1] + 1 == MAX_COL { self.clamp(s, r) } else { r };
        for row in r[0]..=r[2] {
            for c in r[1]..=r[3] {
                let from = if down { (r[0], c) } else { (row, r[1]) };
                if from != (row, c) {
                    let mut cell = self.cell(s, from.0, from.1);
                    cell.text = self.shift(&cell.text, s, from, s, (row, c));
                    out.insert((row, c), cell);
                }
            }
        }
        self.tx(|t| Self::write_cells(t, s, out))
    }

    /// Fill up (from the last row) or left (from the last column).
    pub fn fill_back(&mut self, s: u32, r: [i32; 4], up: bool) -> Res {
        let r = self.clamp_if_full(s, r);
        let mut out = HashMap::new();
        for row in r[0]..=r[2] {
            for c in r[1]..=r[3] {
                let from = if up { (r[2], c) } else { (row, r[3]) };
                if from != (row, c) {
                    let mut cell = self.cell(s, from.0, from.1);
                    cell.text = self.shift(&cell.text, s, from, s, (row, c));
                    out.insert((row, c), cell);
                }
            }
        }
        self.tx(|t| Self::write_cells(t, s, out))
    }

    pub fn autofill(&mut self, s: u32, src: [i32; 4], to: [i32; 4]) -> Res {
        let a = area(s, src);
        let names = self.named_series(s, src, to);
        self.tx(|t| {
            if to[2] > src[2] {
                t.op(|m| m.auto_fill_rows(&a, to[2]))
            } else if to[0] < src[0] {
                t.op(|m| m.auto_fill_rows(&a, to[0]))
            } else if to[3] > src[3] {
                t.op(|m| m.auto_fill_columns(&a, to[3]))
            } else if to[1] < src[1] {
                t.op(|m| m.auto_fill_columns(&a, to[1]))
            } else {
                Ok(())
            }?;
            Self::write_cells(t, s, names)
        })
    }

    /// Text that counts on: day and month names (English and Arabic), and a single
    /// text ending in a number, like "Item 1". The engine covers the other series.
    fn named_series(&self, s: u32, src: [i32; 4], to: [i32; 4]) -> HashMap<(i32, i32), ClipCell> {
        let mut out = HashMap::new();
        let down = to[0] != src[0] || to[2] != src[2];
        let (first, last) = if down { (src[0], src[2]) } else { (src[1], src[3]) };
        let (from, end) = if down { (to[0], to[2]) } else { (to[1], to[3]) };
        let lanes = if down { src[1]..=src[3] } else { src[0]..=src[2] };
        for lane in lanes {
            let at = |i: i32| if down { (i, lane) } else { (lane, i) };
            let words: Vec<String> = (first..=last).map(|i| self.content(s, at(i).0, at(i).1)).collect();
            if words.iter().any(|w| w.is_empty() || w.starts_with('=')) || self.kind(s, at(first).0, at(first).1) != CellType::Text {
                continue;
            }
            let Some(next) = count_on(&words) else { continue };
            for i in (from..first).chain(last + 1..=end) {
                let like = at(first + (i - first).rem_euclid(last - first + 1));
                let cell = ClipCell { text: next(i - first), link: None, ..self.cell(s, like.0, like.1) };
                out.insert(at(i), cell);
            }
        }
        out
    }

    /// A small financial model, used for the welcome sample, tests and screenshots.
    pub fn sample() -> Doc {
        crate::sample::build()
    }
}

fn num(s: &str) -> Option<f64> {
    s.replace([',', '$', '%', '€', '£'], "").trim().parse().ok()
}

/// Moves the relative references of a formula by a number of rows and columns.
/// Formats a number as Excel does: a half always rounds away from zero, judged on the
/// decimal value people see (1.0185 as a percentage is 101.9%, though its binary form is
/// a hair below). The engine alone would round the binary value, and exact halves to even.
pub fn show_number(n: f64, fmt: &str) -> Shown {
    let n = if n.fract() == 0.0 { n } else { round_for(n, fmt).unwrap_or(n) };
    let f = ironcalc_base::number_format::format_number(n, fmt, "en");
    Shown { text: f.text, color: f.color, error: f.error }
}

/// `n` rounded to the decimals a plain number format shows. None for dates, fractions,
/// exponents and scaled formats, which the engine handles by itself.
fn round_for(n: f64, fmt: &str) -> Option<f64> {
    let sections: Vec<String> = {
        let (mut v, mut quoted, mut bracket) = (vec![String::new()], false, false);
        let mut it = fmt.chars();
        while let Some(c) = it.next() {
            match c {
                '"' => quoted = !quoted,
                _ if quoted => {}
                '\\' | '_' | '*' => {
                    it.next();
                }
                '[' => bracket = true,
                ']' => bracket = false,
                _ if bracket => {}
                ';' => v.push(String::new()),
                c => v.last_mut().unwrap().push(c),
            }
        }
        v
    };
    let f = if n < 0.0 && sections.len() > 1 { &sections[1] } else { &sections[0] };
    let digit = |c: char| matches!(c, '0' | '#' | '?');
    let end = f.rfind(digit)?;
    if f.contains(|c: char| c.is_ascii_alphabetic() || c == '/') || f[end + 1..].starts_with(',') {
        return None;
    }
    let decimals = f.split_once('.').map_or(0, |x| x.1.chars().filter(|c| digit(*c)).count());
    let percent = 100f64.powi(f.matches('%').count() as i32);
    let unit = 10f64.powi(decimals as i32);
    let x = n * percent * unit * (1.0 + 1e-15);
    (x.abs() < 1e15).then(|| x.round() / unit / percent)
}

pub struct Shown {
    pub text: String,
    /// Index of a colour named in the format, like `[Red]`.
    pub color: Option<i32>,
    pub error: Option<String>,
}

const LISTS: &[&[&str]] = &[
    &["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
    &["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    &["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
    &["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    &["الأحد", "الاثنين", "الثلاثاء", "الأربعاء", "الخميس", "الجمعة", "السبت"],
    &["يناير", "فبراير", "مارس", "أبريل", "مايو", "يونيو", "يوليو", "أغسطس", "سبتمبر", "أكتوبر", "نوفمبر", "ديسمبر"],
    &["كانون الثاني", "شباط", "آذار", "نيسان", "أيار", "حزيران", "تموز", "آب", "أيلول", "تشرين الأول", "تشرين الثاني", "كانون الأول"],
];

/// The rule a run of words follows: given an offset from the first, the word there.
fn count_on(words: &[String]) -> Option<Box<dyn Fn(i32) -> String>> {
    for list in LISTS {
        let n = list.len() as i32;
        let at: Option<Vec<i32>> = words.iter().map(|w| list.iter().position(|l| l.to_lowercase() == w.trim().to_lowercase()).map(|i| i as i32)).collect();
        let Some(at) = at else { continue };
        let step = if at.len() > 1 { (at[1] - at[0]).rem_euclid(n) } else { 1 };
        if !at.windows(2).all(|w| (w[1] - w[0]).rem_euclid(n) == step) {
            continue;
        }
        let (first, w) = (at[0], &words[0]);
        let upper = w.to_uppercase() == *w && w.to_lowercase() != *w;
        let lower = w.to_lowercase() == *w && w.to_uppercase() != *w;
        return Some(Box::new(move |i| {
            let t = list[(first + i * step).rem_euclid(n) as usize];
            if upper { t.to_uppercase() } else if lower { t.to_lowercase() } else { t.to_string() }
        }));
    }
    let [w] = words else { return None };
    let cut = w.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let (head, digits) = (w[..cut].to_string(), &w[cut..]);
    let n: i64 = digits.parse().ok().filter(|_| !head.is_empty() && digits.len() < 16)?;
    let width = digits.len();
    Some(Box::new(move |i| format!("{head}{:0width$}", (n + i as i64).abs())))
}

pub fn shift_formula(f: &str, dr: i32, dc: i32) -> String {
    use crate::refs::{tokens, Tok};
    let mut out = String::with_capacity(f.len() + 8);
    let mut last = 0;
    for t in tokens(f) {
        let Tok::Ref { span, cells, .. } = t else { continue };
        out.push_str(&f[last..span.start]);
        last = span.end;
        let moved: Option<Vec<String>> = cells.iter().map(|c| c.moved(dr, dc)).collect();
        match moved {
            Some(v) => out.push_str(&v.join(":")),
            None => out.push_str("#REF!"),
        }
    }
    out.push_str(&f[last..]);
    out
}

/// Runs `f`; a crash in it becomes an error that says what went wrong and where.
fn caught<T>(f: impl FnOnce() -> Res<T>) -> Res<T> {
    use std::cell::RefCell;
    use std::panic::{catch_unwind, set_hook, take_hook, AssertUnwindSafe};
    thread_local!(static PLACE: RefCell<String> = const { RefCell::new(String::new()) });
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        let before = take_hook();
        set_hook(Box::new(move |info| {
            if let Some(l) = info.location() {
                PLACE.with(|p| *p.borrow_mut() = format!("{}:{}", short_path(l.file()), l.line()));
            }
            before(info);
        }));
    });
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|e| {
        let what = e
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| e.downcast_ref::<&str>().copied())
            .unwrap_or("unknown error");
        Err(format!("internal error: {what} (at {})", PLACE.with(|p| p.borrow().clone())))
    })
}

/// A source file from its crate on, without the folders of the computer it was built on.
fn short_path(file: &str) -> String {
    let parts: Vec<&str> = file.split(['/', '\\']).collect();
    let src = parts.iter().rposition(|p| *p == "src").unwrap_or(0);
    parts[src.saturating_sub(1)..].join("/")
}

/// Says what a file is when it has the name of an xlsx file but is something else.
fn not_xlsx(bytes: &[u8]) -> Res {
    if bytes.is_empty() {
        return Err("the file is empty".into());
    }
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        let name: Vec<u8> = "EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes).collect();
        return Err(if bytes.windows(name.len()).any(|w| w == name) {
            "it is protected with a password".into()
        } else {
            "it is an old Excel workbook (.xls) with another name. Rename it to end in .xls".into()
        });
    }
    if !bytes.starts_with(b"PK") {
        return Err("it is not an Excel workbook".into());
    }
    Ok(())
}

fn load_csv(bytes: &[u8], ext: &str, name: &str) -> Res<Model<'static>> {
    let text = match bytes {
        [0xFF, 0xFE, rest @ ..] => String::from_utf16_lossy(
            &rest.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>(),
        ),
        b => String::from_utf8_lossy(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b)).into_owned(),
    };
    let first = text.lines().next().unwrap_or("");
    let count = |c: char| first.matches(c).count();
    let sep = if ext == "tsv" {
        b'\t'
    } else {
        *[b',', b';', b'\t', b'|'].iter().rev().max_by_key(|b| count(**b as char)).unwrap()
    };
    let mut m = blank_model()?;
    m.workbook.name = name.into();
    let mut rd = csv::ReaderBuilder::new()
        .delimiter(sep)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    for (i, rec) in rd.records().enumerate() {
        let rec = rec.map_err(|e| format!("This file is not valid CSV: {e}"))?;
        if i as i32 >= MAX_ROW {
            return Err("This file has more rows than a worksheet can hold (1,048,576)".into());
        }
        for (j, v) in rec.iter().enumerate().take(MAX_COL as usize) {
            if !v.is_empty() {
                m.set_user_input(0, i as i32 + 1, j as i32 + 1, v.to_string())?;
            }
        }
    }
    Ok(m)
}

/// Values and formulas from .xls, .xlsb and .ods.
fn load_legacy(path: &Path) -> Res<Model<'static>> {
    use calamine::{open_workbook_auto, Data, Reader};
    let mut wb = open_workbook_auto(path).map_err(|e| e.to_string())?;
    let mut m = blank_model()?;
    let names = wb.sheet_names();
    for (i, n) in names.iter().enumerate() {
        if i > 0 {
            m.new_sheet();
        }
        m.rename_sheet_by_index(i as u32, n)?;
    }
    let mut formulas = vec![];
    for (i, n) in names.iter().enumerate() {
        let s = i as u32;
        let Ok(range) = wb.worksheet_range(n) else { continue };
        let (r0, c0) = range.start().unwrap_or((0, 0));
        for (r, c, v) in range.used_cells() {
            let (r, c) = ((r as u32 + r0) as i32 + 1, (c as u32 + c0) as i32 + 1);
            match v {
                Data::Int(n) => m.update_cell_with_number(s, r, c, *n as f64)?,
                Data::Float(n) => m.update_cell_with_number(s, r, c, *n)?,
                Data::Bool(b) => m.update_cell_with_bool(s, r, c, *b)?,
                Data::String(t) => m.update_cell_with_text(s, r, c, t)?,
                Data::DateTime(d) => {
                    m.update_cell_with_number(s, r, c, d.as_f64())?;
                    let mut st = m.get_style_for_cell(s, r, c)?;
                    st.num_fmt = if d.as_f64().fract() == 0.0 { "yyyy-mm-dd" } else { "yyyy-mm-dd hh:mm" }.into();
                    m.set_cell_style(s, r, c, &st)?;
                }
                Data::DateTimeIso(t) | Data::DurationIso(t) => m.set_user_input(s, r, c, t.clone())?,
                _ => {}
            }
        }
        if let Ok(f) = wb.worksheet_formula(n) {
            let (r0, c0) = f.start().unwrap_or((0, 0));
            for (r, c, v) in f.used_cells() {
                if !v.is_empty() {
                    let (r, c) = ((r as u32 + r0) as i32 + 1, (c as u32 + c0) as i32 + 1);
                    let v = match v.strip_prefix("of:") {
                        Some(v) => from_ods(v),
                        None => v.to_string(),
                    };
                    formulas.push((s, r, c, m.get_cell_value_by_index(s, r, c)?));
                    m.set_user_input(s, r, c, format!("={}", v.trim_start_matches('=')))?;
                }
            }
        }
    }
    m.evaluate();
    // A formula we can't work out keeps the value the file had for it.
    for (s, r, c, old) in formulas {
        let now = m.get_formatted_cell_value(s, r, c)?;
        if matches!(now.as_str(), "#ERROR!" | "#NAME?" | "#N/IMPL!") {
            match old {
                CellValue::Number(n) => m.update_cell_with_number(s, r, c, n)?,
                CellValue::String(t) => m.update_cell_with_text(s, r, c, &t)?,
                CellValue::Boolean(b) => m.update_cell_with_bool(s, r, c, b)?,
                CellValue::None => {}
            }
        }
    }
    m.evaluate();
    Ok(m)
}

/// OpenDocument formula syntax to Excel's: `SUM([.A1:.B2];[$Sheet.C3])` to `SUM(A1:B2,Sheet!C3)`.
fn from_ods(f: &str) -> String {
    let mut out = String::new();
    let (mut text, mut array) = (false, false);
    let mut it = f.chars();
    while let Some(ch) = it.next() {
        match ch {
            '"' => {
                text = !text;
                out.push(ch);
            }
            _ if text => out.push(ch),
            '{' | '}' => {
                array = ch == '{';
                out.push(ch);
            }
            '|' if array => out.push(';'),
            ';' => out.push(','),
            '[' => {
                let (mut part, mut quoted) = (String::new(), false);
                let push = |p: &mut String, out: &mut String| {
                    // Split at the last dot: what comes before it is the sheet.
                    let (sheet, cell) = p.rsplit_once('.').unwrap_or(("", p));
                    let sheet = sheet.trim_start_matches('$');
                    if !sheet.is_empty() {
                        out.push_str(sheet);
                        out.push('!');
                    }
                    out.push_str(cell);
                    p.clear();
                };
                for ch in it.by_ref() {
                    match ch {
                        '\'' => {
                            quoted = !quoted;
                            part.push(ch);
                        }
                        ']' if !quoted => break,
                        ':' if !quoted => {
                            push(&mut part, &mut out);
                            out.push(':');
                        }
                        _ => part.push(ch),
                    }
                }
                push(&mut part, &mut out);
            }
            _ => out.push(ch),
        }
    }
    out
}

