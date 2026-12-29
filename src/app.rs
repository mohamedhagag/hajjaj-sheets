//! Application state and every command the ribbon, menus and keyboard share.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Context, Key, KeyboardShortcut, Modifiers, ViewportCommand};
use ironcalc_base::cell::CellValue;
use ironcalc_base::types::{CellType, FontScheme, Link, SheetState};
use ironcalc_base::BorderArea;

use crate::carry::col_name;
use crate::dialogs::Dialog;
use crate::doc::{area, Clip, Doc, PasteKind, Res, COL_PX, MAX_COL, MAX_ROW, ROW_PX};
use crate::edit::Edit;
use crate::grid::Grid;
use crate::refs::range_name;
use crate::ribbon::Tab;
use crate::theme::{self, FontBook, Pal};

#[derive(Clone, Copy, Debug)]
pub struct View {
    /// The cell typing goes into.
    pub active: (i32, i32),
    /// The fixed and moving corners of the selection.
    pub anchor: (i32, i32),
    pub head: (i32, i32),
    /// Scroll offset in unzoomed pixels.
    pub scroll: [f64; 2],
}

impl Default for View {
    fn default() -> Self {
        View { active: (1, 1), anchor: (1, 1), head: (1, 1), scroll: [0.0; 2] }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Merge {
    Center,
    Cells,
    Across,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dir {
    Down,
    Right,
    Up,
    Left,
}

#[derive(Clone, Debug)]
pub enum After {
    New,
    Open(Option<PathBuf>),
    Quit,
    Restart,
}

#[derive(Clone, Debug)]
pub enum Cmd {
    New,
    Open(Option<PathBuf>),
    Save,
    SaveAs,
    SaveTo(PathBuf),
    ExportCsv,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste(u8), // index into PASTE
    Painter,
    Style(&'static str, String),
    Toggle(&'static str),
    Font(String),
    Border(&'static str),
    BorderColor(String),
    Merge(Merge),
    Unmerge,
    Decimals(i32),
    Insert { rows: bool, after: bool },
    Delete { rows: bool },
    InsertCells { down: bool },
    DeleteCells { up: bool },
    ClearAll,
    ClearContents,
    ClearFormats,
    Fill(Dir),
    NumberRows,
    AutoSum(&'static str),
    InsertFn(String),
    Sort(bool),
    Filter,
    ReapplyFilter,
    ClearFilters,
    Dedupe,
    FreezeAt,
    FreezeRow,
    FreezeCol,
    Unfreeze,
    Gridlines,
    Rtl,
    Hide { rows: bool, hide: bool },
    RowHeight(f64),
    ColWidth(f64),
    AutofitCols,
    AutofitRows,
    Find { replace: bool },
    Select([i32; 4]),
    SelectAll,
    Goto(String),
    Sheet(u32),
    NewSheet,
    DeleteSheet(u32),
    CopySheet(u32),
    MoveSheet(u32, u32),
    HideSheet(u32),
    ShowSheet(u32),
    ColorSheet(u32, String),
    RenameSheet(u32),
    Zoom(f32),
    Dark,
    Dlg(Dialog),
    ClearLink,
    OpenLink,
    Recalc,
    Proceed(After),
    CheckUpdates,
    AutoUpdate,
    MakeDefault,
    Restart,
}

pub const PASTE: [PasteKind; 4] =
    [PasteKind::All, PasteKind::Values, PasteKind::Formats, PasteKind::Transpose];

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dark: bool,
    pub recent: Vec<PathBuf>,
    pub no_auto_update: bool,
    /// When updates were last looked for, in seconds since 1970.
    pub update_checked: u64,
}

enum Job {
    Pick(mpsc::Receiver<Option<PathBuf>>, bool),
    Load(mpsc::Receiver<Res<Doc>>, PathBuf),
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub until: Instant,
}

pub struct App {
    pub doc: Doc,
    pub views: HashMap<u32, View>,
    pub edit: Option<Edit>,
    pub clip: Option<Clip>,
    pub paste_kind: PasteKind,
    pub painter: Option<Clip>,
    pub dialog: Option<Dialog>,
    pub find: Option<crate::dialogs::Find>,
    pub toast: Option<Toast>,
    pub zoom: f32,
    pub tab: Tab,
    pub fonts: FontBook,
    pub grid: Grid,
    pub settings: Settings,
    settings_path: Option<PathBuf>,
    pub cmds: Vec<Cmd>,
    pub functions: Vec<String>,
    pub fill_color: String,
    pub font_color: String,
    pub border_color: String,
    pub renaming: Option<(u32, String, bool)>,
    pub name_box: Option<String>,
    pub notice: Option<String>,
    pub stats: (u64, u32, [i32; 4], Stats),
    /// What to do once the pending save has succeeded.
    pub after_save: Option<After>,
    job: Option<Job>,
    quitting: bool,
    restart: bool,
    pub updates: Option<crate::update::Target>,
    /// Whether someone asked for this check and expects an answer.
    update_job: Option<(mpsc::Receiver<crate::update::Status>, bool)>,
    /// A newer version that is in place and starts next time.
    pub updated: Option<String>,
    title: String,
    input: crate::input::Queue,
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Stats {
    pub count: usize,
    pub nums: usize,
    pub sum: f64,
    pub min: f64,
    pub max: f64,
}

impl App {
    pub fn new(ctx: &Context, doc: Doc, settings_path: Option<PathBuf>) -> App {
        let settings: Settings = settings_path
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let fonts = FontBook::new(ctx);
        theme::apply(ctx, settings.dark);
        ctx.options_mut(|o| {
            o.zoom_with_keyboard = false;
            o.input_options.line_scroll_speed = 60.0; // points for each notch of a wheel; egui has 40
        });
        let mut a = App {
            doc,
            views: HashMap::new(),
            edit: None,
            clip: None,
            paste_kind: PasteKind::All,
            painter: None,
            dialog: None,
            find: None,
            toast: None,
            zoom: 1.0,
            tab: Tab::Home,
            fonts,
            grid: Grid::default(),
            settings,
            settings_path,
            cmds: vec![],
            functions: crate::function_names::engine_function_names(),
            fill_color: "#FFF2CC".into(),
            font_color: "#C00000".into(),
            border_color: "#000000".into(),
            renaming: None,
            name_box: None,
            notice: None,
            stats: Default::default(),
            after_save: None,
            job: None,
            quitting: false,
            restart: false,
            updates: crate::update::target(),
            update_job: None,
            updated: None,
            title: String::new(),
            input: Default::default(),
        };
        a.opened();
        a
    }

    pub fn pal(&self) -> Pal {
        Pal::get(self.settings.dark)
    }

    // ------------------------------------------------------------- selection

    pub fn view(&self) -> View {
        let id = self.doc.ws(self.doc.sheet()).sheet_id;
        self.views.get(&id).copied().unwrap_or_default()
    }
    pub fn view_mut(&mut self) -> &mut View {
        let id = self.doc.ws(self.doc.sheet()).sheet_id;
        self.views.entry(id).or_default()
    }
    /// The selected range, grown to cover any merged cell it touches.
    pub fn sel(&self) -> [i32; 4] {
        let v = self.view();
        self.grow([
            v.anchor.0.min(v.head.0),
            v.anchor.1.min(v.head.1),
            v.anchor.0.max(v.head.0),
            v.anchor.1.max(v.head.1),
        ])
    }
    pub fn grow(&self, mut r: [i32; 4]) -> [i32; 4] {
        let full = (r[0] == 1 && r[2] == MAX_ROW) || (r[1] == 1 && r[3] == MAX_COL);
        if full {
            return r;
        }
        let merges = &self.doc.ws(self.doc.sheet()).merged_cells;
        loop {
            let old = r;
            for m in merges {
                if m.intersects(r[0], r[1], r[3] - r[1] + 1, r[2] - r[0] + 1) {
                    r = [r[0].min(m.row), r[1].min(m.column), r[2].max(m.last_row()), r[3].max(m.last_column())];
                }
            }
            if r == old {
                return r;
            }
        }
    }
    pub fn select(&mut self, r: [i32; 4]) {
        let v = self.view_mut();
        v.active = (r[0], r[1]);
        v.anchor = v.active;
        v.head = (r[2], r[3]);
    }
    pub fn select_cell(&mut self, r: i32, c: i32) {
        let (r, c) = (r.clamp(1, MAX_ROW), c.clamp(1, MAX_COL));
        let (r, c) = self.doc.ws(self.doc.sheet()).merge_anchor(r, c);
        self.select([r, c, r, c]);
        self.grid.reveal = Some((r, c));
    }
    /// The range a data command works on: the selection, or the table around one cell.
    pub fn data_range(&self) -> [i32; 4] {
        let r = self.sel();
        if r[0] == r[2] && r[1] == r[3] {
            self.doc.region(self.doc.sheet(), r[0], r[1])
        } else {
            self.doc.clamp(self.doc.sheet(), r)
        }
    }
    /// Text over data in the first row reads as a header.
    pub fn has_header(&self, r: [i32; 4]) -> bool {
        let s = self.doc.sheet();
        r[2] > r[0]
            && (r[1]..=r[3]).all(|c| self.doc.is_empty(s, r[0], c) || self.doc.kind(s, r[0], c) == CellType::Text)
            && ((r[1]..=r[3]).any(|c| self.doc.kind(s, r[0] + 1, c) != CellType::Text)
                || self.doc.style_of(s, r[0], r[1]).font.b && !self.doc.style_of(s, r[0] + 1, r[1]).font.b)
    }

    pub fn selection_stats(&mut self) -> Stats {
        let (s, r) = (self.doc.sheet(), self.sel());
        if self.stats.0 == self.doc.rev && self.stats.1 == s && self.stats.2 == r {
            return self.stats.3;
        }
        let mut st = Stats { min: f64::INFINITY, max: f64::NEG_INFINITY, ..Default::default() };
        let u = self.grid.used(&self.doc);
        let b = [r[0], r[1], r[2].min(u[2].max(r[0])), r[3].min(u[3].max(r[1]))];
        if b[2] > b[0] || b[3] > b[1] {
            for row in b[0]..=b[2] {
                for c in b[1]..=b[3] {
                    match self.doc.value(s, row, c) {
                        CellValue::None => {}
                        CellValue::String(t) if t.is_empty() => {}
                        CellValue::Number(n) => {
                            st.count += 1;
                            st.nums += 1;
                            st.sum += n;
                            st.min = st.min.min(n);
                            st.max = st.max.max(n);
                        }
                        _ => st.count += 1,
                    }
                }
            }
        }
        self.stats = (self.doc.rev, s, r, st);
        st
    }

    // --------------------------------------------------------------- helpers

    pub fn say(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast { text: text.into(), error: false, until: Instant::now() + Duration::from_secs(4) });
    }
    pub fn check(&mut self, r: Res) {
        if let Err(e) = r {
            let time = Duration::from_secs(6 + e.chars().count() as u64 / 15); // long enough to read it
            self.toast = Some(Toast { text: e, error: true, until: Instant::now() + time });
        }
    }

    fn opened(&mut self) {
        self.views.clear();
        self.edit = None;
        self.clip = None;
        self.painter = None;
        self.dialog = None;
        self.renaming = None;
        self.grid = Grid::default();
        if !self.doc.visible(self.doc.sheet()) {
            if let Some(s) = (0..self.doc.sheet_count()).find(|s| self.doc.visible(*s)) {
                let _ = self.doc.m.set_selected_sheet(s);
            }
        }
        let c = &self.doc.carry;
        self.notice = if !c.lost.is_empty() {
            Some(format!("Saving from here will leave out: {}.", c.lost.join(", ")))
        } else if c.kept.iter().any(|k| k == "charts" || k == "images" || k == "comments") {
            Some(format!("This workbook has {}. They aren't shown here, but they are kept when you save.", c.kept.join(", ")))
        } else {
            None
        };
    }

    fn save_settings(&self) {
        if let Some(p) = &self.settings_path {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(p, serde_json::to_vec_pretty(&self.settings).unwrap_or_default());
        }
    }

    fn remember(&mut self, p: &Path) {
        self.settings.recent.retain(|x| x != p);
        self.settings.recent.insert(0, p.into());
        self.settings.recent.truncate(10);
        self.save_settings();
    }

    /// Looks for a new version at most every few hours. Called once the window is up.
    pub fn auto_update(&mut self, ctx: &Context) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let due = now.abs_diff(self.settings.update_checked) > 4 * 3600;
        if self.updates.is_some() && !self.settings.no_auto_update && due {
            self.settings.update_checked = now;
            self.save_settings();
            self.find_updates(ctx, false);
        }
    }

    fn find_updates(&mut self, ctx: &Context, asked: bool) {
        let Some(t) = self.updates.clone() else { return };
        if let Some((_, a)) = &mut self.update_job {
            *a |= asked;
        } else if self.updated.is_none() {
            let c = ctx.clone();
            self.update_job = Some((crate::update::start(t, move || c.request_repaint()), asked));
        }
        if asked {
            self.say(match &self.updated {
                Some(v) => format!("Version {v} is ready: restart to use it"),
                None => "Checking for updates…".into(),
            });
        }
    }

    fn poll_update(&mut self) {
        use crate::update::Status::*;
        let Some((rx, asked)) = &self.update_job else { return };
        let (Ok(s), asked) = (rx.try_recv(), *asked) else { return };
        self.update_job = None;
        match s {
            Installed(v) => {
                self.say(format!("Version {v} is installed. Restart when it suits you."));
                self.updated = Some(v);
            }
            Current if asked => self.say(format!("Version {} is the latest", crate::update::VERSION)),
            Failed(e) if asked => self.check(Err(format!("Could not update: {e}"))),
            _ => {} // being offline is not worth interrupting anyone for
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self.job, Some(Job::Load(..)))
    }

    pub fn load(&mut self, ctx: &Context, path: PathBuf) {
        let (tx, rx) = mpsc::channel();
        let (p, c) = (path.clone(), ctx.clone());
        std::thread::Builder::new()
            .stack_size(64 << 20) // deeply nested formulas recurse
            .spawn(move || {
                let _ = tx.send(Doc::open(&p));
                c.request_repaint();
            })
            .expect("can start a thread");
        self.job = Some(Job::Load(rx, path));
    }

    fn pick(&mut self, ctx: &Context, save: bool, name: &str, csv: bool) {
        let mut d = rfd::AsyncFileDialog::new();
        if let Some(dir) = self.doc.path.as_ref().and_then(|p| p.parent()) {
            d = d.set_directory(dir);
        }
        d = if save && csv {
            d.add_filter("CSV (current sheet)", &["csv"])
        } else if save {
            d.add_filter("Excel workbook", &["xlsx"])
        } else {
            d.add_filter("Spreadsheets", &["xlsx", "xlsm", "xltx", "xls", "xlsb", "ods", "csv", "tsv", "txt"])
                .add_filter("All files", &["*"])
        };
        let (tx, rx) = mpsc::channel();
        let c = ctx.clone();
        // The dialog is created here (macOS needs the main thread) and awaited elsewhere.
        if save {
            let f = d.set_file_name(name).save_file();
            std::thread::spawn(move || {
                let _ = tx.send(pollster::block_on(f).map(|h| h.path().to_path_buf()));
                c.request_repaint();
            });
        } else {
            let f = d.pick_file();
            std::thread::spawn(move || {
                let _ = tx.send(pollster::block_on(f).map(|h| h.path().to_path_buf()));
                c.request_repaint();
            });
        }
        self.job = Some(Job::Pick(rx, save));
    }

    fn poll_job(&mut self, ctx: &Context) {
        match &self.job {
            Some(Job::Pick(rx, save)) => match rx.try_recv() {
                Ok(p) => {
                    let save = *save;
                    self.job = None;
                    if let Some(mut p) = p {
                        if save {
                            let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
                            let known = ["xlsx", "csv", "tsv", "txt"].contains(&ext.as_str());
                            if !known {
                                // Never put xlsx data under another format's name.
                                let mut n = p.into_os_string();
                                n.push(".xlsx");
                                p = n.into();
                            }
                            if !known && p.exists() {
                                // The file dialog asked about the name as typed, not this one.
                                self.after_save = None;
                                self.check(Err(format!("{} already exists. Choose it by its full name to replace it.", p.file_name().unwrap_or_default().to_string_lossy())));
                            } else {
                                self.cmds.push(Cmd::SaveTo(p));
                            }
                        } else {
                            self.load(ctx, p);
                        }
                    } else {
                        self.after_save = None;
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.job = None;
                    self.check(Err("The file dialog could not be opened".into()));
                }
                _ => {}
            },
            Some(Job::Load(rx, path)) => {
                if let Ok(r) = rx.try_recv() {
                    let path = path.clone();
                    self.job = None;
                    match r {
                        Ok(d) => {
                            self.doc = d;
                            self.opened();
                            self.remember(&path);
                        }
                        Err(e) => {
                            self.settings.recent.retain(|x| *x != path);
                            self.check(Err(e));
                        }
                    }
                }
            }
            None => {}
        }
    }

    /// Runs `after` now, or asks about unsaved changes first.
    fn guard(&mut self, ctx: &Context, after: After) {
        if self.doc.dirty() {
            self.dialog = Some(Dialog::Unsaved(after));
        } else {
            self.proceed(ctx, after);
        }
    }

    pub fn proceed(&mut self, ctx: &Context, after: After) {
        match after {
            After::New => {
                self.doc = Doc::blank();
                self.opened();
            }
            After::Open(Some(p)) => self.load(ctx, p),
            After::Open(None) => self.pick(ctx, false, "", false),
            After::Quit => self.quitting = true,
            After::Restart => (self.quitting, self.restart) = (true, true),
        }
    }

    /// Reads a style flag of the active cell.
    fn flag(&self, what: &str) -> bool {
        let (r, c) = self.view().active;
        let st = self.doc.style_of(self.doc.sheet(), r, c);
        match what {
            "font.b" => st.font.b,
            "font.i" => st.font.i,
            "font.u" => st.font.u,
            "font.strike" => st.font.strike,
            _ => st.alignment.is_some_and(|a| a.wrap_text),
        }
    }

    // -------------------------------------------------------------- commands

    pub fn run(&mut self, ctx: &Context, cmd: Cmd) {
        // Finish typing first, except for commands that act on the formula itself.
        let pointing = self.edit.as_ref().is_some_and(|e| e.is_formula());
        let keeps = match cmd {
            Cmd::InsertFn(_) | Cmd::Zoom(_) | Cmd::Dark => true,
            Cmd::Sheet(_) | Cmd::Dlg(Dialog::Functions { .. }) => pointing,
            _ => false,
        };
        if self.edit.is_some() && !keeps {
            if !self.commit(ctx) {
                return;
            }
        }
        let s = self.doc.sheet();
        let sel = self.sel();
        let (ar, ac) = self.view().active;
        let one = |c: f64| c.max(0.0);
        let r: Res = match cmd {
            Cmd::New => {
                self.guard(ctx, After::New);
                Ok(())
            }
            Cmd::Open(p) => {
                self.guard(ctx, After::Open(p));
                Ok(())
            }
            Cmd::Proceed(a) => {
                self.proceed(ctx, a);
                Ok(())
            }
            Cmd::Save => match self.doc.path.clone() {
                Some(p) if self.doc.native => {
                    if !self.doc.carry.lost.is_empty() && !self.doc.loss_accepted {
                        self.dialog = Some(Dialog::Loss(p));
                    } else {
                        self.cmds.push(Cmd::SaveTo(p));
                    }
                    Ok(())
                }
                _ => {
                    self.pick(ctx, true, &format!("{}.xlsx", self.doc.name), false);
                    Ok(())
                }
            },
            Cmd::SaveAs => {
                self.pick(ctx, true, &format!("{}.xlsx", self.doc.name), false);
                Ok(())
            }
            Cmd::ExportCsv => {
                self.pick(ctx, true, &format!("{}.csv", self.doc.ws(s).name), true);
                Ok(())
            }
            Cmd::SaveTo(p) => {
                if self.doc.path.as_ref() == Some(&p) && !self.doc.carry.lost.is_empty() && !self.doc.loss_accepted {
                    self.dialog = Some(Dialog::Loss(p));
                    return;
                }
                // Exporting a CSV is a copy; the workbook itself stays unsaved.
                let csv = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv") || e.eq_ignore_ascii_case("tsv"));
                let keep = (self.doc.path.clone(), self.doc.name.clone(), self.doc.native, self.doc.dirty());
                let r = self.doc.save(&p);
                if r.is_ok() {
                    self.say(format!("Saved {}", p.file_name().unwrap_or_default().to_string_lossy()));
                    if csv && self.doc.sheet_count() > 1 {
                        (self.doc.path, self.doc.name, self.doc.native) = (keep.0, keep.1, keep.2);
                        if keep.3 {
                            self.doc.rev += 1;
                        }
                    } else {
                        self.remember(&p);
                    }
                    if let Some(a) = self.after_save.take() {
                        self.proceed(ctx, a);
                    }
                }
                r
            }
            Cmd::CheckUpdates => {
                self.find_updates(ctx, true);
                Ok(())
            }
            Cmd::MakeDefault => match crate::register::make_default() {
                Ok(m) => {
                    self.say(m);
                    Ok(())
                }
                Err(e) => Err(e),
            },
            Cmd::AutoUpdate => {
                self.settings.no_auto_update ^= true;
                self.save_settings();
                self.auto_update(ctx);
                Ok(())
            }
            Cmd::Restart => {
                self.guard(ctx, After::Restart);
                Ok(())
            }
            Cmd::Quit => {
                self.guard(ctx, After::Quit);
                Ok(())
            }
            Cmd::Undo | Cmd::Redo => {
                if let Some((s2, r)) = self.doc.step(matches!(cmd, Cmd::Undo)) {
                    let s2 = if self.doc.visible(s2) { s2 } else { s };
                    let _ = self.doc.m.set_selected_sheet(s2.min(self.doc.sheet_count() - 1));
                    self.select(r);
                    self.grid.reveal = Some((r[0], r[1]));
                }
                Ok(())
            }
            Cmd::Copy | Cmd::Cut => {
                let cut = matches!(cmd, Cmd::Cut);
                let clip = self.doc.copy(s, sel, cut);
                // An empty string would leave the old system clipboard in place.
                ctx.copy_text(if clip.text.is_empty() { " ".into() } else { clip.text.clone() });
                self.clip = Some(clip);
                Ok(())
            }
            Cmd::Paste(k) => {
                self.paste_kind = PASTE[k as usize];
                ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
                Ok(())
            }
            Cmd::Painter => {
                self.painter = if self.painter.is_some() { None } else { Some(self.doc.copy(s, sel, false)) };
                Ok(())
            }
            Cmd::Style(k, v) => {
                let depth = self.doc.undo_depth();
                let r = self.doc.style(s, sel, k, &v);
                if k == "font.size" || k == "font.size_delta" {
                    self.grow_rows(ctx, sel);
                    self.doc.join_since(depth);
                }
                r
            }
            Cmd::Toggle(k) => {
                let on = !self.flag(k);
                let depth = self.doc.undo_depth();
                let r = self.doc.style(s, sel, k, if on { "true" } else { "false" });
                if k == "alignment.wrap_text" && on {
                    self.grow_rows(ctx, sel);
                    self.doc.join_since(depth);
                }
                r
            }
            Cmd::Font(name) => self.doc.restyle(s, sel, |st| {
                st.font.name = name.clone();
                st.font.scheme = FontScheme::None; // otherwise Excel shows the theme font
            }),
            Cmd::Border(kind) => {
                let json = |kind: &str, style: &str| {
                    serde_json::from_value::<BorderArea>(serde_json::json!({
                        "item": { "style": style, "color": self.border_color }, "type": kind
                    }))
                    .map_err(|e| e.to_string())
                };
                let (kind, style) = match kind {
                    "Thick" => ("Outer", "medium"),
                    "Double" => ("Bottom", "double"),
                    k => (k, "thin"),
                };
                let r = self.doc.clamp_if_full(s, sel);
                json(kind, style).and_then(|b| self.doc.tx(|t| t.style(|m| m.set_area_with_border(&area(s, r), &b))))
            }
            Cmd::BorderColor(c) => {
                self.border_color = c;
                Ok(())
            }
            Cmd::Merge(kind) => {
                let r = self.doc.clamp_if_full(s, sel);
                let a = area(s, r);
                let filled = (r[0]..=r[2]).flat_map(|r1| (r[1]..=r[3]).map(move |c| (r1, c)));
                let filled = filled.filter(|(r, c)| !self.doc.is_empty(s, *r, *c)).count();
                let res = self.doc.tx(|t| {
                    t.op(|m| match kind {
                        Merge::Center => m.merge_cells_center(&a),
                        Merge::Cells => m.merge_cells(&a),
                        Merge::Across => m.merge_cells_across(&a),
                    })
                });
                if res.is_ok() && filled > 1 && kind != Merge::Across {
                    self.say("Merged. Only the first cell's value was kept. Press Ctrl+Z to undo.");
                }
                res
            }
            Cmd::Unmerge => self.doc.tx(|t| t.op(|m| m.unmerge_cells(&area(s, sel)))),
            Cmd::Decimals(d) => {
                let fmt = self.doc.style_of(s, ar, ac).num_fmt;
                let shown = self.doc.text(s, ar, ac);
                self.doc.style(s, sel, "num_fmt", &decimals(&fmt, &shown, d))
            }
            Cmd::Insert { rows, after } => {
                let (a, b) = if rows { (sel[0], sel[2]) } else { (sel[1], sel[3]) };
                let n = b - a + 1;
                let max = if rows { MAX_ROW } else { MAX_COL };
                if n == max {
                    Err("Select fewer rows or columns to insert".into())
                } else {
                    self.doc.insert(s, rows, if after { b + 1 } else { a }, n)
                }
            }
            Cmd::Delete { rows } => {
                let (a, b) = if rows { (sel[0], sel[2]) } else { (sel[1], sel[3]) };
                let n = b - a + 1;
                if n == if rows { MAX_ROW } else { MAX_COL } {
                    self.doc.tx(|t| t.op(|m| m.range_clear_all(&area(s, sel))))
                } else {
                    let r = self.doc.delete(s, rows, a, n);
                    self.select_cell(if rows { a } else { ar }, if rows { ac } else { a });
                    r
                }
            }
            Cmd::InsertCells { down } => self.doc.slide(s, sel, down, true),
            Cmd::DeleteCells { up } => self.doc.slide(s, sel, up, false),
            Cmd::ClearAll => self.doc.tx(|t| t.op(|m| m.range_clear_all(&area(s, sel)))),
            Cmd::ClearContents => self.doc.tx(|t| t.op(|m| m.range_clear_contents(&area(s, sel)))),
            Cmd::ClearFormats => self.doc.tx(|t| t.style(|m| m.range_clear_formatting(&area(s, sel)))),
            Cmd::Fill(d) => {
                let mut r = sel;
                // On a single row, Ctrl+D copies from the row above, as in Excel.
                match d {
                    Dir::Down if r[0] == r[2] && r[0] > 1 => r[0] -= 1,
                    Dir::Right if r[1] == r[3] && r[1] > 1 => r[1] -= 1,
                    _ => {}
                }
                match d {
                    Dir::Down | Dir::Right => self.doc.fill(s, r, d == Dir::Down),
                    _ => self.doc.fill_back(s, r, d == Dir::Up),
                }
            }
            Cmd::NumberRows => {
                let r = if sel[0] == sel[2] {
                    // One cell: number down alongside the table next to it.
                    let b = self.doc.region(s, ar, ac);
                    [ar, ac, b[2].max(ar), ac]
                } else {
                    self.doc.clamp_if_full(s, sel)
                };
                let n = r[2] - r[0] + 1;
                if n == 1 {
                    Err("Select the cells to number, or a cell next to a table".into())
                } else {
                    let cells = (0..n)
                        .map(|i| {
                            let mut c = self.doc.cell(s, r[0] + i, r[1]);
                            c.text = (i + 1).to_string();
                            c.is_spill = false;
                            ((r[0] + i, r[1]), c)
                        })
                        .collect();
                    self.select([r[0], r[1], r[2], r[1]]);
                    self.doc.tx(|t| Doc::write_cells(t, s, cells))
                }
            }
            Cmd::AutoSum(f) => self.auto_sum(ctx, f),
            Cmd::InsertFn(f) => {
                self.insert_function(&f);
                Ok(())
            }
            Cmd::Sort(asc) => {
                let mut r = self.data_range();
                let key = if (r[1]..=r[3]).contains(&ac) { ac } else { r[1] };
                r[0] += self.has_header(r) as i32;
                self.doc.sort(s, r, &[(key, asc)])
            }
            Cmd::Filter => {
                let r = self.data_range();
                self.doc.toggle_filter(s, r)
            }
            Cmd::ReapplyFilter => {
                let f = self.doc.filters.clone();
                self.doc.reapply_filter(s, f)
            }
            Cmd::ClearFilters => {
                let before = self.doc.filters.clone();
                let id = self.doc.ws(s).sheet_id;
                if let Some(f) = self.doc.filters.get_mut(&id) {
                    f.allowed.clear();
                }
                self.doc.reapply_filter(s, before)
            }
            Cmd::Dedupe => {
                let r = self.data_range();
                let h = self.has_header(r);
                self.doc.remove_duplicates(s, r, h).map(|n| {
                    self.say(match n {
                        0 => "No duplicate rows found".into(),
                        1 => "Removed 1 duplicate row".into(),
                        n => format!("Removed {n} duplicate rows"),
                    })
                })
            }
            Cmd::FreezeAt => self.freeze(ar - 1, ac - 1),
            Cmd::FreezeRow => self.freeze(1, 0),
            Cmd::FreezeCol => self.freeze(0, 1),
            Cmd::Unfreeze => self.freeze(0, 0),
            Cmd::Gridlines => {
                let on = self.doc.ws(s).show_grid_lines;
                self.doc.tx(|t| t.style(|m| m.set_show_grid_lines(s, !on)))
            }
            Cmd::Rtl => {
                self.doc.toggle_rtl(s);
                Ok(())
            }
            Cmd::Hide { rows, hide } => self.doc.tx(|t| {
                t.style(|m| {
                    if rows {
                        m.set_rows_hidden(s, sel[0], sel[2], hide)
                    } else {
                        m.set_columns_hidden(s, sel[1], sel[3], hide)
                    }
                })
            }),
            Cmd::RowHeight(pt) => {
                let r = self.doc.clamp_if_full(s, sel);
                self.doc.tx(|t| t.style(|m| m.set_rows_height(s, r[0], r[2], one(pt * 4.0 / 3.0 / ROW_PX))))
            }
            Cmd::ColWidth(w) => {
                self.doc.tx(|t| t.style(|m| m.set_columns_width(s, sel[1], sel[3], one(w * 7.0 / COL_PX))))
            }
            Cmd::AutofitCols => self.autofit_cols(ctx, sel[1], sel[3]),
            Cmd::AutofitRows => self.autofit_rows(ctx, sel[0], sel[2]),
            Cmd::Find { replace } => {
                let f = self.find.get_or_insert_with(Default::default);
                f.replace = replace;
                f.focus = true;
                Ok(())
            }
            Cmd::Select(r) => {
                self.select(r);
                self.grid.reveal = Some((r[0], r[1]));
                Ok(())
            }
            Cmd::SelectAll => {
                // First press selects the table, second the sheet.
                let b = self.doc.region(s, ar, ac);
                let all = [1, 1, MAX_ROW, MAX_COL];
                let single = b[0] == b[2] && b[1] == b[3];
                let r = if sel == b || single { all } else { b };
                let v = self.view_mut();
                v.anchor = (r[0], r[1]);
                v.head = (r[2], r[3]);
                if r == all {
                    v.active = (1, 1);
                }
                Ok(())
            }
            Cmd::Goto(t) => self.goto(&t),
            Cmd::Sheet(i) => {
                let _ = self.doc.m.set_selected_sheet(i.min(self.doc.sheet_count() - 1));
                Ok(())
            }
            Cmd::NewSheet => {
                let r = self.doc.tx(|t| t.op(|m| m.new_sheet()));
                let last = self.doc.sheet_count() - 1;
                if r.is_ok() {
                    if last > s + 1 {
                        let d = self.doc.undo_depth();
                        let _ = self.doc.tx(|t| t.op(|m| m.move_sheet(last, s + 1)));
                        self.doc.join_since(d - 1);
                    }
                    let _ = self.doc.m.set_selected_sheet(s + 1);
                }
                r
            }
            Cmd::DeleteSheet(i) => {
                if (0..self.doc.sheet_count()).filter(|x| self.doc.visible(*x)).count() < 2 {
                    Err("A workbook needs at least one visible sheet".into())
                } else {
                    let name = self.doc.ws(i).name.clone();
                    let r = self.doc.tx(|t| t.op(|m| m.delete_sheet(i)));
                    if r.is_ok() {
                        let n = self.doc.sheet_count();
                        let near = (0..n).filter(|x| self.doc.visible(*x)).min_by_key(|x| x.abs_diff(i.min(n - 1)));
                        let _ = self.doc.m.set_selected_sheet(near.unwrap_or(0));
                        self.say(format!("Deleted “{name}”. Press Ctrl+Z to bring it back."));
                    }
                    r
                }
            }
            Cmd::CopySheet(i) => {
                let rtl = self.doc.rtl.contains(&self.doc.ws(i).sheet_id);
                let r = self.doc.tx(|t| t.op(|m| m.duplicate_sheet(i)));
                if r.is_ok() {
                    let _ = self.doc.m.set_selected_sheet(i + 1);
                    if rtl {
                        let id = self.doc.ws(i + 1).sheet_id;
                        self.doc.rtl.insert(id);
                    }
                }
                r
            }
            Cmd::MoveSheet(i, to) => {
                let to = to.min(self.doc.sheet_count() - 1);
                let r = if i == to { Ok(()) } else { self.doc.tx(|t| t.op(|m| m.move_sheet(i, to))) };
                if r.is_ok() {
                    let _ = self.doc.m.set_selected_sheet(to);
                }
                r
            }
            Cmd::HideSheet(i) => {
                let n = self.doc.sheet_count();
                match (0..n).filter(|x| *x != i && self.doc.visible(*x)).min_by_key(|x| x.abs_diff(i)) {
                    Some(next) => {
                        let r = self.doc.tx(|t| t.op(|m| m.hide_sheet(i)));
                        let _ = self.doc.m.set_selected_sheet(next);
                        r
                    }
                    None => Err("A workbook needs at least one visible sheet".into()),
                }
            }
            Cmd::ShowSheet(i) => {
                let r = self.doc.tx(|t| t.op(|m| m.unhide_sheet(i)));
                let _ = self.doc.m.set_selected_sheet(i);
                r
            }
            Cmd::ColorSheet(i, c) => {
                let c = if c.is_empty() { Ok(Default::default()) } else { ironcalc_base::types::Color::from_param(&c) };
                c.and_then(|c| self.doc.tx(|t| t.style(|m| m.set_sheet_color(i, &c))))
            }
            Cmd::RenameSheet(i) => {
                self.renaming = Some((i, self.doc.ws(i).name.clone(), true));
                Ok(())
            }
            Cmd::Zoom(z) => {
                self.zoom = z.clamp(0.25, 4.0);
                Ok(())
            }
            Cmd::Dark => {
                self.settings.dark = !self.settings.dark;
                theme::apply(ctx, self.settings.dark);
                self.grid.clear();
                self.save_settings();
                Ok(())
            }
            Cmd::Dlg(d) => {
                self.dialog = Some(d);
                Ok(())
            }
            Cmd::ClearLink => self.doc.tx(|t| t.op(|m| m.delete_cell_link(s, ar, ac))),
            Cmd::OpenLink => {
                match self.doc.m.get_cell_link(s, ar, ac) {
                    Ok(Some(Link::External { target, .. })) => {
                        // Only schemes a browser or mail app handles: a cell must not launch programs.
                        if ["http://", "https://", "mailto:"].iter().any(|p| target.to_lowercase().starts_with(p)) {
                            ctx.open_url(egui::OpenUrl::new_tab(target));
                        } else {
                            self.say(format!("This link was not opened for safety: {target}"));
                        }
                    }
                    Ok(Some(Link::Internal { location, .. })) => {
                        let r = self.goto(&location);
                        self.check(r);
                    }
                    _ => {}
                }
                Ok(())
            }
            Cmd::Recalc => {
                self.doc.m.evaluate();
                self.doc.rev += 1;
                Ok(())
            }
        };
        self.check(r);
    }

    fn freeze(&mut self, rows: i32, cols: i32) -> Res {
        let s = self.doc.sheet();
        self.view_mut().scroll = [0.0; 2];
        self.doc.tx(|t| {
            t.style(|m| m.set_frozen_rows_count(s, rows))?;
            t.style(|m| m.set_frozen_columns_count(s, cols))
        })
    }

    pub fn goto(&mut self, text: &str) -> Res {
        let text = text.trim().trim_start_matches(['=', '#']).to_string();
        let names = self.doc.m.get_defined_name_list();
        let target = names
            .iter()
            .find(|n| n.0.eq_ignore_ascii_case(&text))
            .map(|n| n.2.trim_start_matches('=').to_string())
            .unwrap_or(text.clone());
        let f = format!("={target}");
        let found = crate::refs::tokens(&f).into_iter().find_map(|t| match t {
            crate::refs::Tok::Ref { full, sheet, cells, .. } if full == (1..f.len()) => {
                Some((sheet, crate::refs::bounds(&cells)))
            }
            _ => None,
        });
        if let Some((sheet, r)) = found {
            if let Some(n) = sheet {
                let i = (0..self.doc.sheet_count()).find(|i| self.doc.ws(*i).name.eq_ignore_ascii_case(&n));
                let i = i.ok_or_else(|| format!("There is no sheet called “{n}”"))?;
                if !self.doc.visible(i) {
                    return Err(format!("“{n}” is hidden"));
                }
                self.doc.m.set_selected_sheet(i)?;
            }
            self.select(r);
            self.grid.reveal = Some((r[0], r[1]));
            return Ok(());
        }
        if !ironcalc_base::expressions::utils::is_valid_identifier(&text) {
            return Err(format!("“{text}” is not a cell, range or valid name"));
        }
        // A new name typed into the name box names the selection.
        let s = self.doc.sheet();
        let r = format!("{}!{}", quote(&self.doc.ws(s).name), absolute(self.sel()));
        self.doc.tx(|t| t.op(|m| m.new_defined_name(&text, None, &r)))?;
        self.say(format!("“{text}” now refers to {r}"));
        Ok(())
    }

    fn auto_sum(&mut self, _ctx: &Context, f: &str) -> Res {
        let s = self.doc.sheet();
        let r = self.sel();
        let (ar, ac) = self.view().active;
        let is_num = |r: i32, c: i32| {
            r >= 1 && c >= 1 && matches!(self.doc.value(s, r, c), CellValue::Number(_))
        };
        if r[2] > r[0] || r[3] > r[1] {
            // A block: totals go in its last row if empty, else in the row below.
            let r = self.doc.clamp_if_full(s, r);
            let mut cells = HashMap::new();
            if r[0] == r[2] {
                let last_empty = self.doc.is_empty(s, r[0], r[3]);
                let (end, at) = if last_empty { (r[3] - 1, r[3]) } else { (r[3], r[3] + 1) };
                let mut c = self.doc.cell(s, r[0], at);
                c.text = format!("={f}({})", range_name([r[0], r[1], r[0], end]));
                c.style.num_fmt = self.doc.style_of(s, r[0], end).num_fmt;
                cells.insert((r[0], at), c);
            } else {
                let last_empty = (r[1]..=r[3]).all(|c| self.doc.is_empty(s, r[2], c));
                let (end, at) = if last_empty { (r[2] - 1, r[2]) } else { (r[2], r[2] + 1) };
                for col in r[1]..=r[3] {
                    if (r[0]..=end).any(|x| is_num(x, col)) {
                        let mut c = self.doc.cell(s, at, col);
                        c.text = format!("={f}({})", range_name([r[0], col, end, col]));
                        c.style.num_fmt = self.doc.style_of(s, end, col).num_fmt;
                        cells.insert((at, col), c);
                    }
                }
            }
            return self.doc.tx(|t| Doc::write_cells(t, s, cells));
        }
        // One cell: guess the numbers above, else to the left, and let the user confirm.
        let mut guess = None;
        if is_num(ar - 1, ac) {
            let mut top = ar - 1;
            while is_num(top - 1, ac) {
                top -= 1;
            }
            guess = Some([top, ac, ar - 1, ac]);
        } else if is_num(ar, ac - 1) {
            let mut left = ac - 1;
            while is_num(ar, left - 1) {
                left -= 1;
            }
            guess = Some([ar, left, ar, ac - 1]);
        }
        let inner = guess.map(range_name).unwrap_or_default();
        self.start_edit(Some(format!("={f}({inner})")), false);
        if let Some(e) = &mut self.edit {
            e.set_caret(e.text.chars().count() - 1);
        }
        Ok(())
    }

    // ---------------------------------------------------------------- frame

    pub fn shortcuts(&mut self, ctx: &Context) {
        if self.dialog.is_some() || self.busy() {
            return;
        }
        let c = Modifiers::COMMAND;
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        let alt = Modifiers::ALT;
        let text_focus = ctx.text_edit_focused() && self.edit.is_none();
        let grid_only = !ctx.text_edit_focused() && self.edit.is_none();
        let mut hit = vec![];
        ctx.input_mut(|i| {
            let mut on = |m: Modifiers, k: Key| i.consume_shortcut(&KeyboardShortcut::new(m, k));
            // More modifiers first: egui matches Ctrl+S for Ctrl+Shift+S too.
            if on(cs, Key::S) {
                hit.push(Cmd::SaveAs);
            }
            if on(c, Key::S) {
                hit.push(Cmd::Save);
            }
            if on(c, Key::O) {
                hit.push(Cmd::Open(None));
            }
            if on(c, Key::N) {
                hit.push(Cmd::New);
            }
            if on(c, Key::F) {
                hit.push(Cmd::Find { replace: false });
            }
            if on(c, Key::H) {
                hit.push(Cmd::Find { replace: true });
            }
            if on(Modifiers::NONE, Key::F9) {
                hit.push(Cmd::Recalc);
            }
            if on(c, Key::PageDown) {
                hit.push(Cmd::Sheet(u32::MAX));
            }
            if on(c, Key::PageUp) {
                hit.push(Cmd::Sheet(u32::MAX - 1));
            }
            if !grid_only || text_focus {
                return;
            }
            let table: &[(Modifiers, Key, Cmd)] = &[
                (cs, Key::Z, Cmd::Redo),
                (c, Key::Z, Cmd::Undo),
                (c, Key::Y, Cmd::Redo),
                (cs, Key::V, Cmd::Paste(1)),
                (c, Key::B, Cmd::Toggle("font.b")),
                (c, Key::I, Cmd::Toggle("font.i")),
                (c, Key::U, Cmd::Toggle("font.u")),
                (cs, Key::X, Cmd::Toggle("font.strike")),
                (c, Key::D, Cmd::Fill(Dir::Down)),
                (c, Key::R, Cmd::Fill(Dir::Right)),
                (c, Key::A, Cmd::SelectAll),
                (cs, Key::L, Cmd::Filter),
                (c, Key::K, Cmd::Dlg(Dialog::link())),
                (cs, Key::Num1, Cmd::Style("num_fmt", "#,##0.00".into())),
                (cs, Key::Num3, Cmd::Style("num_fmt", "d-mmm-yy".into())),
                (cs, Key::Num4, Cmd::Style("num_fmt", "$#,##0.00".into())),
                (cs, Key::Num5, Cmd::Style("num_fmt", "0%".into())),
                (cs, Key::Num7, Cmd::Border("Outer")),
                (cs, Key::Num9, Cmd::Hide { rows: true, hide: false }),
                (c, Key::Num9, Cmd::Hide { rows: true, hide: true }),
                (c, Key::Num0, Cmd::Hide { rows: false, hide: true }),
                (c, Key::Num1, Cmd::Dlg(Dialog::format())),
                (alt, Key::Equals, Cmd::AutoSum("SUM")),
                (cs, Key::Plus, Cmd::Insert { rows: true, after: false }),
                (c, Key::Plus, Cmd::Insert { rows: true, after: false }),
                (c, Key::Minus, Cmd::Delete { rows: true }),
            ];
            for (m, k, cmd) in table {
                if on(*m, *k) {
                    hit.push(cmd.clone());
                }
            }
        });
        for h in hit {
            let sel = self.sel();
            let whole_cols = sel[0] == 1 && sel[2] == MAX_ROW;
            let whole_rows = sel[1] == 1 && sel[3] == MAX_COL;
            self.cmds.push(match h {
                Cmd::Sheet(n) => {
                    let (n, s) = (n == u32::MAX, self.doc.sheet() as i64);
                    let step = if n { 1 } else { -1 };
                    let mut i = s + step;
                    while i >= 0 && i < self.doc.sheet_count() as i64 && !self.doc.visible(i as u32) {
                        i += step;
                    }
                    if i < 0 || i >= self.doc.sheet_count() as i64 {
                        continue;
                    }
                    Cmd::Sheet(i as u32)
                }
                // Ctrl +/- act on whole rows or columns, otherwise on the cells.
                Cmd::Insert { .. } if whole_cols => Cmd::Insert { rows: false, after: false },
                Cmd::Insert { .. } if !whole_rows => Cmd::InsertCells { down: true },
                Cmd::Delete { .. } if whole_cols => Cmd::Delete { rows: false },
                Cmd::Delete { .. } if !whole_rows => Cmd::DeleteCells { up: true },
                h => h,
            });
        }
    }

    /// Opens the first file here if nothing is open yet, and the others in their own windows.
    #[cfg(target_os = "macos")]
    fn open_from_finder(&mut self, ctx: &Context) {
        for p in crate::finder::take(ctx) {
            let free = self.doc.path.is_none() && !self.doc.dirty() && self.edit.is_none() && !self.busy();
            match &self.updates {
                Some(t) if !free => {
                    let _ = crate::update::relaunch(t, Some(&p));
                }
                _ => self.guard(ctx, After::Open(Some(p))),
            }
        }
    }

    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.fonts.poll(&ctx) {
            self.grid.clear();
            ctx.request_repaint();
        }
        self.poll_job(&ctx);
        self.poll_update();
        if matches!(self.job, Some(Job::Load(..))) {
            // The open workbook is about to be replaced: don't accept edits that would vanish.
            ctx.input_mut(|i| i.events.clear());
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            self.commit(&ctx);
            if self.doc.dirty() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.dialog = Some(Dialog::Unsaved(After::Quit));
            }
        }
        if let Some(p) = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone())) {
            self.cmds.push(Cmd::Open(Some(p)));
        }
        #[cfg(target_os = "macos")]
        self.open_from_finder(&ctx);
        self.shortcuts(&ctx);
        self.editor_keys(&ctx);
        crate::ribbon::top(self, ui);
        crate::ribbon::bottom(self, ui);
        crate::grid::show(self, ui);
        crate::dialogs::show(self, &ctx);
        crate::ribbon::toast(self, &ctx);

        for cmd in std::mem::take(&mut self.cmds) {
            self.run(&ctx, cmd);
            ctx.request_repaint();
        }
        if self.input.waiting() {
            ctx.request_repaint();
        }
        if self.quitting && self.job.is_none() {
            if let (true, Some(t)) = (std::mem::take(&mut self.restart), &self.updates) {
                let _ = crate::update::relaunch(t, self.doc.path.as_deref());
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        let title = format!("{}{} — Hajjaj Sheets", if self.doc.dirty() { "• " } else { "" }, self.doc.name);
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    pub fn hidden_sheets(&self) -> Vec<(u32, String)> {
        (0..self.doc.sheet_count())
            .filter(|s| self.doc.ws(*s).state == SheetState::Hidden)
            .map(|s| (s, self.doc.ws(s).name.clone()))
            .collect()
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _: &Context, raw: &mut egui::RawInput) {
        self.input.pace(raw);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.frame(ui);
    }
}

pub fn quote(n: &str) -> String {
    ironcalc_base::expressions::utils::quote_name(n)
}

pub fn absolute(r: [i32; 4]) -> String {
    let a = format!("${}${}", col_name(r[1]), r[0]);
    if r[0] == r[2] && r[1] == r[3] { a } else { format!("{a}:${}${}", col_name(r[3]), r[2]) }
}

/// Adds or removes decimal places in every numeric section of a format.
pub fn decimals(fmt: &str, shown: &str, d: i32) -> String {
    if fmt.eq_ignore_ascii_case("general") {
        let now = shown.split_once('.').map_or(0, |x| x.1.chars().take_while(char::is_ascii_digit).count());
        let n = (now as i32 + d).clamp(0, 30) as usize;
        return if n == 0 { "0".into() } else { format!("0.{}", "0".repeat(n)) };
    }
    let step = |sec: &str| {
        let b: Vec<char> = sec.chars().collect();
        // The last digit placeholder outside quotes, escapes and brackets.
        let (mut last, mut dot, mut i, mut quoted, mut bracket) = (None, None, 0, false, false);
        while i < b.len() {
            match b[i] {
                '"' => quoted = !quoted,
                '[' if !quoted => bracket = true,
                ']' if !quoted => bracket = false,
                '\\' | '_' | '*' if !quoted => i += 1,
                '.' if !quoted && !bracket => dot = Some(i),
                '0' | '#' | '?' if !quoted && !bracket && !matches!(b.get(i.wrapping_sub(1)), Some('+' | '-')) => last = Some(i),
                _ => {}
            }
            i += 1;
        }
        let Some(last) = last else { return sec.to_string() };
        let mut b = b;
        match (dot, d > 0) {
            (Some(_), true) => b.insert(last + 1, '0'),
            (None, true) => {
                b.insert(last + 1, '.');
                b.insert(last + 2, '0');
            }
            (Some(p), false) if last > p => {
                b.remove(last);
                if last == p + 1 {
                    b.remove(p);
                }
            }
            _ => {}
        }
        b.into_iter().collect()
    };
    if fmt.contains(['y', 'd', 'h']) && !fmt.contains('0') {
        return fmt.into(); // dates have no decimals
    }
    fmt.split(';').map(step).collect::<Vec<_>>().join(";")
}

#[cfg(test)]
mod tests {
    use super::decimals;
    #[test]
    fn decimal_places() {
        assert_eq!(decimals("general", "12.5", 1), "0.00");
        assert_eq!(decimals("#,##0", "", 1), "#,##0.0");
        assert_eq!(decimals("$#,##0.0;[Red]($#,##0.0)", "", -1), "$#,##0;[Red]($#,##0)");
        assert_eq!(decimals("0%", "", 1), "0.0%");
        assert_eq!(decimals("yyyy-mm-dd", "", 1), "yyyy-mm-dd");
    }
}
