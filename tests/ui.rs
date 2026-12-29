//! Drives the real interface headlessly: real events in, real pixels out.
//! Set SHOTS=dir to keep screenshots.

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::{kittest::Queryable, Harness};
use hajjaj_sheets::{app::{App, Cmd}, doc::Doc, refs::range_name};

struct T(Harness<'static, App>);

impl T {
    fn new(doc: Doc) -> T {
        T::paced(doc, 0.25)
    }
    /// With this many seconds from frame to frame.
    fn paced(doc: Doc, dt: f32) -> T {
        let mut h = Harness::builder()
            .with_size([1360.0, 820.0])
            .with_max_steps(12)
            .with_step_dt(dt)
            .build_eframe(move |cc| App::new(&cc.egui_ctx, doc, None));
        h.run_ok();
        T(h)
    }
    fn app(&self) -> &App {
        self.0.state()
    }
    fn steps(&mut self, n: usize) {
        self.0.run_steps(n);
    }
    fn key(&mut self, m: Modifiers, k: Key) {
        self.0.key_press_modifiers(m, k);
        self.steps(3);
    }
    fn press(&mut self, k: Key) {
        self.key(Modifiers::NONE, k);
    }
    fn typ(&mut self, s: &str) {
        for c in s.chars() {
            self.0.event(Event::Text(c.to_string()));
            self.steps(1);
        }
        self.steps(2);
    }
    fn at(&self, r: i32, c: i32) -> Pos2 {
        let g = &self.app().grid;
        g.geo.unwrap().rect(&g.rows, &g.cols, [r, c, r, c]).center()
    }
    fn button(&mut self, p: Pos2, b: PointerButton, down: bool, m: Modifiers) {
        self.0.event(Event::PointerMoved(p));
        self.0.event(Event::PointerButton { pos: p, button: b, pressed: down, modifiers: m });
        self.steps(2);
    }
    fn click(&mut self, p: Pos2) {
        self.button(p, PointerButton::Primary, true, Modifiers::NONE);
        self.button(p, PointerButton::Primary, false, Modifiers::NONE);
        // Far enough apart not to read as a double click.
        self.steps(30);
    }
    fn right(&mut self, p: Pos2) {
        self.button(p, PointerButton::Secondary, true, Modifiers::NONE);
        self.button(p, PointerButton::Secondary, false, Modifiers::NONE);
        self.steps(4);
    }
    fn drag(&mut self, a: Pos2, b: Pos2, m: Modifiers) {
        self.0.input_mut().modifiers = m;
        self.button(a, PointerButton::Primary, true, m);
        self.0.event(Event::PointerMoved(a + (b - a) * 0.5));
        self.steps(1);
        self.0.event(Event::PointerMoved(b));
        self.steps(2);
        self.button(b, PointerButton::Primary, false, m);
        self.0.input_mut().modifiers = Modifiers::NONE;
        self.steps(30);
    }
    fn menu(&mut self, label: &str) {
        self.0.get_by_label(label).click();
        self.steps(5);
    }
    fn run(&mut self, c: Cmd) {
        self.0.state_mut().cmds.push(c);
        self.steps(4);
    }
    fn text(&self, r: i32, c: i32) -> String {
        let d = &self.app().doc;
        d.text(d.sheet(), r, c)
    }
    fn formula(&self, r: i32, c: i32) -> String {
        let d = &self.app().doc;
        d.content(d.sheet(), r, c)
    }
    fn sel(&self) -> String {
        range_name(self.app().sel())
    }
    fn handle(&self) -> Pos2 {
        let g = &self.app().grid;
        let geo = g.geo.unwrap();
        let r = geo.rect(&g.rows, &g.cols, self.app().sel());
        if geo.rtl { r.left_bottom() } else { r.right_bottom() }
    }
    fn shot(&mut self, name: &str) {
        if let Ok(d) = std::env::var("SHOTS") {
            self.0.render().unwrap().save(format!("{d}/{name}.png")).unwrap();
        }
    }
    fn fill(&mut self, r: i32, c: i32, rows: &[&[&str]]) {
        for (i, row) in rows.iter().enumerate() {
            for (j, v) in row.iter().enumerate() {
                self.0.state_mut().doc.set(0, r + i as i32, c + j as i32, v).unwrap();
            }
        }
        self.steps(2);
    }
}

const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };

#[test]
fn typing_navigation_and_undo() {
    let mut t = T::new(Doc::blank());
    t.typ("12");
    t.press(Key::Enter);
    t.typ("30");
    t.press(Key::Enter);
    t.typ("=SUM(A1:A2");
    t.press(Key::Enter);
    assert_eq!((t.text(3, 1).as_str(), t.formula(3, 1).as_str()), ("42", "=SUM(A1:A2)"));
    assert_eq!(t.sel(), "A4");
    t.key(CTRL, Key::Z);
    assert_eq!(t.text(3, 1), "");
    t.key(CTRL, Key::Y);
    assert_eq!(t.text(3, 1), "42");
    t.key(CTRL, Key::Home);
    t.key(CTRL | Modifiers::SHIFT, Key::ArrowDown);
    assert_eq!(t.sel(), "A1:A3");
    t.press(Key::Delete);
    assert_eq!(t.text(1, 1), "");
    t.key(CTRL, Key::Z);
    assert_eq!(t.text(1, 1), "12");
    // F2 edits in place, Escape cancels
    t.key(CTRL, Key::Home);
    t.press(Key::F2);
    t.typ("9");
    t.press(Key::Escape);
    assert_eq!(t.text(1, 1), "12");
    t.press(Key::F2);
    t.typ("9");
    t.press(Key::Tab);
    assert_eq!((t.text(1, 1).as_str(), t.sel().as_str()), ("129", "B1"));
}

#[test]
fn pointing_and_completion_build_formulas() {
    let mut t = T::new(Doc::blank());
    t.fill(1, 1, &[&["5", "6"], &["7", "8"]]);
    let (a, b, at) = (t.at(1, 1), t.at(2, 2), t.at(4, 1));
    t.click(at);
    t.typ("=su");
    t.press(Key::ArrowDown);
    t.press(Key::ArrowUp);
    t.shot("completion");
    t.press(Key::Tab);
    assert_eq!(t.app().edit.as_ref().unwrap().text, "=SUM(");
    t.drag(a, b, Modifiers::NONE);
    assert_eq!(t.app().edit.as_ref().unwrap().text, "=SUM(A1:B2");
    t.shot("pointing");
    t.press(Key::Enter);
    assert_eq!(t.text(4, 1), "26");
    // Arrow keys point too, F4 locks
    let p = t.at(4, 3);
    t.click(p);
    t.typ("=");
    t.press(Key::ArrowUp);
    t.press(Key::F4);
    t.press(Key::Enter);
    assert_eq!(t.formula(4, 3), "=$C$3");
}

#[test]
fn copy_cut_paste_and_special() {
    let mut t = T::new(Doc::blank());
    t.fill(1, 1, &[&["1", "=A1*10"], &["2", "=A2*10"]]);
    let (a, b) = (t.at(1, 1), t.at(2, 2));
    t.drag(a, b, Modifiers::NONE);
    assert_eq!(t.sel(), "A1:B2");
    t.0.event(Event::Copy);
    t.steps(3);
    let text = t.app().clip.as_ref().unwrap().text.clone();
    assert_eq!(text, "1\t10\n2\t20");
    let p = t.at(5, 3);
    t.click(p);
    t.0.event(Event::Paste(text.clone()));
    t.steps(3);
    assert_eq!((t.formula(5, 4).as_str(), t.text(6, 4).as_str()), ("=C5*10", "20"));
    // Values only
    let p = t.at(8, 1);
    t.click(p);
    t.0.state_mut().paste_kind = hajjaj_sheets::doc::PasteKind::Values;
    t.0.event(Event::Paste(text.clone()));
    t.steps(3);
    assert_eq!(t.formula(8, 2), "10");
    // Transpose
    let p = t.at(12, 1);
    t.click(p);
    t.0.state_mut().paste_kind = hajjaj_sheets::doc::PasteKind::Transpose;
    t.0.event(Event::Paste(text));
    t.steps(3);
    assert_eq!((t.text(12, 1).as_str(), t.text(12, 2).as_str()), ("1", "2"));
    // One cell pasted over many
    t.run(Cmd::Select([1, 2, 1, 2]));
    t.0.event(Event::Copy);
    t.steps(3);
    t.run(Cmd::Select([1, 6, 3, 7]));
    t.0.event(Event::Paste("10".into()));
    t.steps(3);
    assert_eq!((t.formula(3, 7).as_str(), t.formula(1, 6).as_str()), ("=F3*10", "=E1*10"));
    t.key(CTRL, Key::Z);
    assert_eq!(t.formula(1, 6), "");
    // Cut moves, and formulas that pointed at the cells... keep their own text
    t.run(Cmd::Select([1, 1, 2, 2]));
    t.0.event(Event::Cut);
    t.steps(3);
    let text = t.app().clip.as_ref().unwrap().text.clone();
    t.run(Cmd::Select([20, 1, 20, 1]));
    t.0.event(Event::Paste(text));
    t.steps(3);
    assert_eq!((t.text(1, 1).as_str(), t.formula(20, 2).as_str(), t.text(21, 2).as_str()), ("", "=A20*10", "20"));
    // From another program
    t.run(Cmd::Select([30, 1, 30, 1]));
    t.0.event(Event::Paste("x\t1,5\n\"a\nb\"\t=1+2".into()));
    t.steps(3);
    assert_eq!((t.text(30, 1).as_str(), t.text(31, 1).as_str(), t.text(31, 2).as_str()), ("x", "a\nb", "3"));
}

#[test]
fn fill_handle_counts_copies_and_continues() {
    let mut t = T::new(Doc::blank());
    t.fill(1, 1, &[&["1", "10", "7", "2026-01-30", "Mon"], &["2", "20"]]);
    let drag = |t: &mut T, sel: [i32; 4], to: (i32, i32), m| {
        t.run(Cmd::Select(sel));
        let (a, b) = (t.handle(), t.at(to.0, to.1));
        t.drag(a, b, m);
    };
    drag(&mut t, [1, 1, 2, 2], (6, 2), Modifiers::NONE);
    assert_eq!((t.text(6, 1).as_str(), t.text(6, 2).as_str(), t.sel().as_str()), ("6", "60", "A1:B6"));
    drag(&mut t, [1, 3, 1, 3], (4, 3), Modifiers::NONE);
    assert_eq!(t.text(4, 3), "7");
    drag(&mut t, [1, 3, 1, 3], (4, 3), CTRL);
    assert_eq!(t.text(4, 3), "10");
    drag(&mut t, [1, 4, 1, 4], (3, 4), Modifiers::NONE);
    assert_eq!(t.text(3, 4), "2026-02-01");
    drag(&mut t, [1, 5, 1, 5], (3, 5), Modifiers::NONE);
    assert_eq!(t.text(3, 5), "Wed");
    // Number rows next to a table
    t.fill(10, 2, &[&["a"], &["b"], &["c"]]);
    t.run(Cmd::Select([10, 1, 10, 1]));
    t.run(Cmd::NumberRows);
    assert_eq!((t.text(10, 1).as_str(), t.text(12, 1).as_str(), t.text(13, 1).as_str()), ("1", "3", ""));
}

#[test]
fn right_click_menus_work() {
    let mut t = T::new(Doc::blank());
    t.fill(1, 1, &[&["a", "b"], &["c", "=A2&B1"]]);
    let p = t.at(2, 2);
    t.right(p);
    t.shot("menu_cell");
    assert_eq!(t.sel(), "B2");
    for l in ["Cut", "Copy", "Paste", "Paste special", "Insert", "Delete", "Clear", "Fill", "Merge", "Unmerge cells", "Split text to columns…", "Format cells…"] {
        assert!(t.0.query_all_by_label(l).next().is_some(), "missing {l}");
    }
    t.press(Key::Escape);
    // Row header
    let g = t.app().grid.geo.unwrap();
    let y = t.at(2, 1).y;
    t.right(Pos2::new(g.cells.left() - 10.0, y));
    assert_eq!(t.sel(), "2:2");
    t.shot("menu_row");
    t.menu("Insert row above");
    assert_eq!((t.text(3, 1).as_str(), t.formula(3, 2).as_str()), ("c", "=A3&B1"));
    // Column header
    let x = t.at(1, 1).x;
    t.right(Pos2::new(x, g.cells.top() - 10.0));
    t.menu("Insert column before");
    assert_eq!(t.formula(3, 3), "=B3&C1");
    t.right(Pos2::new(x, g.cells.top() - 10.0));
    t.menu("Delete column");
    assert_eq!(t.formula(3, 2), "=A3&B1");
    t.key(CTRL, Key::Z);
    t.key(CTRL, Key::Z);
    t.key(CTRL, Key::Z);
    assert_eq!(t.formula(2, 2), "=A2&B1");
}

#[test]
fn merge_split_and_shift_cells() {
    use hajjaj_sheets::app::Merge;
    let mut t = T::new(Doc::blank());
    t.fill(1, 1, &[&["Title"], &["Ann,Lee,42"], &["Bob;x"], &["end"]]);
    t.run(Cmd::Select([1, 1, 1, 3]));
    t.run(Cmd::Merge(Merge::Center));
    assert_eq!(t.app().doc.ws(0).merged_cells.len(), 1);
    let p = t.at(1, 2);
    t.click(p);
    assert_eq!(t.sel(), "A1:C1");
    t.press(Key::ArrowDown);
    assert_eq!(t.sel(), "A2");
    t.run(Cmd::Dlg(hajjaj_sheets::dialogs::Dialog::split()));
    t.shot("dialog_split");
    t.menu("Split");
    assert_eq!((t.text(2, 1).as_str(), t.text(2, 2).as_str(), t.text(2, 3).as_str()), ("Ann", "Lee", "42"));
    t.run(Cmd::Select([1, 1, 1, 1]));
    t.run(Cmd::Unmerge);
    assert_eq!(t.app().doc.ws(0).merged_cells.len(), 0);
    t.run(Cmd::Select([3, 1, 3, 1]));
    t.run(Cmd::InsertCells { down: true });
    assert_eq!((t.text(3, 1).as_str(), t.text(5, 1).as_str()), ("", "end"));
    t.run(Cmd::DeleteCells { up: true });
    assert_eq!((t.text(3, 1).as_str(), t.text(4, 1).as_str()), ("Bob;x", "end"));
    t.key(CTRL, Key::Z);
    t.key(CTRL, Key::Z);
    assert_eq!((t.text(3, 1).as_str(), t.text(4, 1).as_str()), ("Bob;x", "end"));
}

#[test]
fn rtl_sheet_mirrors_the_mouse_and_arrows() {
    let mut t = T::new(Doc::sample());
    t.shot("sales");
    t.run(Cmd::Sheet(1));
    t.shot("rtl");
    assert!(t.at(5, 1).x > t.at(5, 2).x, "column A sits on the right");
    let p = t.at(5, 2);
    t.click(p);
    assert_eq!(t.sel(), "B5");
    t.press(Key::ArrowLeft);
    assert_eq!(t.sel(), "C5");
    t.press(Key::ArrowRight);
    assert_eq!(t.sel(), "B5");
    let (a, b) = (t.at(5, 3), t.at(6, 5));
    t.drag(a, b, Modifiers::NONE);
    assert_eq!(t.sel(), "C5:E6");
    // Typing Arabic, in the cell
    let p = t.at(17, 2);
    t.click(p);
    t.typ("مرحبا بكم في 2026");
    t.shot("rtl_edit");
    t.press(Key::Enter);
    assert_eq!(t.text(17, 2), "مرحبا بكم في 2026");
    let p = t.at(17, 2);
    t.click(p);
    t.press(Key::F2);
    t.press(Key::Home);
    t.typ("*");
    t.press(Key::Enter);
    assert_eq!(t.text(17, 2), "*مرحبا بكم في 2026");
    let p = t.at(5, 2);
    t.right(p);
    t.shot("rtl_menu");
}

#[test]
fn formatting_filters_and_dark_mode() {
    let mut t = T::new(Doc::sample());
    t.run(Cmd::Select([5, 1, 6, 1]));
    t.key(CTRL, Key::B);
    assert!(t.app().doc.style_of(0, 6, 1).font.b);
    t.run(Cmd::Font("Arial".into()));
    assert_eq!(t.app().doc.style_of(0, 5, 1).font.name, "Arial");
    t.run(Cmd::Select([5, 3, 5, 3]));
    t.run(Cmd::Decimals(1));
    assert_eq!(t.text(5, 3), "$48,200.0");
    let keep = ["Riyadh".to_string()].into();
    let r = t.0.state_mut().doc.set_filter(0, 1, Some(keep));
    assert!(r.is_ok());
    t.steps(3);
    assert!(t.app().doc.ws(0).is_row_hidden(6).unwrap() && !t.app().doc.ws(0).is_row_hidden(9).unwrap());
    t.run(Cmd::Select([5, 3, 9, 6]));
    t.shot("filtered");
    t.run(Cmd::Undo);
    assert!(!t.app().doc.ws(0).is_row_hidden(6).unwrap());
    t.run(Cmd::Dark);
    t.shot("dark");
    t.run(Cmd::Sheet(1));
    t.shot("dark_rtl");
}

#[test]
fn every_dialog_and_tab_draws() {
    use hajjaj_sheets::{dialogs::Dialog as D, ribbon::Tab};
    let mut t = T::new(Doc::sample());
    t.run(Cmd::Select([5, 3, 12, 6]));
    for (n, d) in [
        ("format", D::format()),
        ("series", D::series()),
        ("link", D::link()),
        ("names", D::names()),
        ("functions", D::functions()),
        ("sort", D::sort()),
        ("highlight", D::Highlight { rule: 2, a: "1".into(), b: "2".into(), style: 1 }),
        ("size", D::Size { rows: true, value: "15".into() }),
        ("keys", D::Shortcuts),
        ("unsaved", D::Unsaved(hajjaj_sheets::app::After::New)),
    ] {
        t.run(Cmd::Dlg(d));
        assert!(t.app().dialog.is_some(), "{n}");
        t.shot(&format!("dialog_{n}"));
        t.press(Key::Escape);
        assert!(t.app().dialog.is_none(), "{n} closes with Escape");
    }
    for tab in [Tab::Insert, Tab::Formulas, Tab::Data, Tab::View] {
        t.0.state_mut().tab = tab;
        t.steps(2);
        t.shot(&format!("tab_{tab:?}"));
    }
    t.run(Cmd::Find { replace: true });
    t.typ("riyadh");
    assert_eq!(t.app().find.as_ref().unwrap().hits.len(), 4);
    t.shot("find");
    let _ = egui::Vec2::ZERO;
}

#[test]
fn filter_popup_picks_values() {
    let mut t = T::new(Doc::sample());
    let g = &t.app().grid;
    let r = g.geo.unwrap().rect(&g.rows, &g.cols, [4, 2, 4, 2]);
    t.click(r.right_bottom() - egui::vec2(12.0, 12.0));
    assert!(t.app().grid.filter.is_some());
    t.shot("filter");
    t.menu("All");
    t.menu("Cairo");
    t.menu("Apply");
    let shown: Vec<i32> = (5..=12).filter(|r| !t.app().doc.ws(0).is_row_hidden(*r).unwrap()).collect();
    assert_eq!(shown, [6, 10]);
}

#[test]
fn sheet_tabs_menu() {
    let mut t = T::new(Doc::sample());
    let p = t.0.get_all_by_label("Sales").last().unwrap().rect().center();
    t.right(p);
    t.shot("menu_tab");
    t.menu("Duplicate");
    assert_eq!(t.app().doc.sheet_count(), 3);
    t.key(CTRL, Key::Z);
    assert_eq!(t.app().doc.sheet_count(), 2);
}

#[test]
fn save_prompt_runs_once_then_continues() {
    use hajjaj_sheets::app::After;
    let mut t = T::new(Doc::blank());
    t.typ("x");
    t.press(Key::Enter);
    let p = std::env::temp_dir().join(format!("hajjaj-{}.xlsx", std::process::id()));
    Doc::sample().save(&p).unwrap();
    t.run(Cmd::Open(Some(p.clone())));
    assert!(t.app().dialog.is_some(), "asks before dropping changes");
    t.menu("Don't save");
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        t.steps(1);
        if t.app().doc.sheet_count() == 2 {
            break;
        }
    }
    assert_eq!(t.app().doc.sheet_count(), 2);
    assert!(t.app().dialog.is_none());
    t.run(Cmd::Proceed(After::New));
    assert_eq!(t.app().doc.sheet_count(), 1);
    std::fs::remove_file(p).unwrap();
}

fn wheel(notches: f32) -> Event {
    Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, notches),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn a_notch_of_the_wheel_is_nine_rows() {
    let mut t = T::paced(Doc::blank(), 1.0 / 60.0);
    let p = t.app().grid.geo.unwrap().cells.center();
    t.0.event(Event::PointerMoved(p));
    t.steps(2);
    let top = |t: &T| t.app().grid.geo.unwrap().scroll[1];
    t.0.event(wheel(-1.0));
    t.steps(60);
    assert!((175.0..=185.0).contains(&top(&t)), "{}", top(&t));
    t.0.event(wheel(1.0));
    t.steps(60);
    assert!(top(&t) < 1.0, "{}", top(&t));
}

/// Run with `cargo test --release --test ui frame_time -- --ignored --nocapture`.
/// FILE=path measures with that workbook.
#[test]
#[ignore]
fn frame_time() {
    use std::time::Instant;
    let p = std::env::var_os("FILE").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/files/big.csv"),
        std::path::PathBuf::from,
    );
    let mut t = T::new(Doc::open(&p).expect("run the speed test in tests/files.rs first"));
    let measure = |t: &mut T, name: &str, k: Option<Key>| {
        let mut v = vec![];
        for _ in 0..200 {
            match k {
                Some(k) => t.0.key_press(k),
                None => t.0.event(wheel(-1.0)),
            }
            let s = Instant::now();
            t.0.step();
            v.push(s.elapsed().as_secs_f64() * 1000.0);
        }
        v.sort_by(f64::total_cmp);
        println!("{name}: median {:.2} ms, 99% under {:.2} ms", v[100], v[197]);
    };
    measure(&mut t, "arrow down", Some(Key::ArrowDown));
    measure(&mut t, "page down", Some(Key::PageDown));
    let p = t.app().grid.geo.unwrap().cells.center();
    t.0.event(Event::PointerMoved(p));
    let before = t.app().grid.geo.unwrap().scroll[1];
    measure(&mut t, "wheel", None);
    assert!(t.app().grid.geo.unwrap().scroll[1] > before, "the wheel scrolls");
}

#[test]
fn a_finished_update_offers_a_restart() {
    let mut t = T::new(Doc::blank());
    assert!(t.app().updates.is_none(), "a source build must not update itself");
    t.0.state_mut().updated = Some("9.9.9".into());
    t.steps(2);
    t.shot("update");
    t.typ("x");
    t.press(Key::Enter);
    t.menu("Restart to update");
    assert!(matches!(t.app().dialog, Some(hajjaj_sheets::dialogs::Dialog::Unsaved(_))), "asks to save first");
}

#[test]
fn double_clicks_fit_columns_and_fill_down() {
    let mut t = T::paced(Doc::blank(), 1.0 / 60.0);
    t.fill(1, 1, &[&["a", "1", "Item 1", "5"], &["b", "2"], &["c"], &["d"], &["a much longer text than fits", ""]]);
    let double = |t: &mut T, p: Pos2| {
        for _ in 0..2 {
            t.button(p, PointerButton::Primary, true, Modifiers::NONE);
            t.button(p, PointerButton::Primary, false, Modifiers::NONE);
        }
        t.steps(30);
    };
    // One click on the handle changes nothing.
    t.run(Cmd::Select([1, 2, 2, 2]));
    let p = t.handle();
    t.click(p);
    assert_eq!((t.sel().as_str(), t.text(3, 2).as_str()), ("B1:B2", ""));
    // The handle: two numbers continue, down to the end of the column beside them.
    t.run(Cmd::Select([1, 2, 2, 2]));
    let p = t.handle();
    double(&mut t, p);
    assert_eq!((t.text(5, 2).as_str(), t.text(6, 2).as_str(), t.sel().as_str()), ("5", "", "B1:B5"));
    t.run(Cmd::Select([1, 3, 1, 3]));
    let p = t.handle();
    double(&mut t, p);
    assert_eq!((t.text(5, 3).as_str(), t.text(6, 3).as_str()), ("Item 5", ""));
    // One number alone is copied, as Excel does.
    t.run(Cmd::Select([1, 4, 1, 4]));
    let p = t.handle();
    double(&mut t, p);
    assert_eq!((t.text(5, 4).as_str(), t.text(6, 4).as_str()), ("5", ""));
    // A heading: on its edge, and anywhere else on it.
    let width = |t: &T, c| t.app().grid.cols.size(c);
    let y = t.app().grid.geo.unwrap().cells.top() - 10.0;
    let was = width(&t, 1);
    let edge = (t.at(1, 1).x + t.at(1, 2).x) / 2.0;
    double(&mut t, Pos2::new(edge, y));
    let fitted = width(&t, 1);
    assert!(fitted > was, "{was} -> {fitted}");
    t.key(CTRL, Key::Z);
    assert_eq!(width(&t, 1), was);
    let x = t.at(1, 1).x;
    double(&mut t, Pos2::new(x, y));
    assert_eq!(width(&t, 1), fitted);
    // A cell opens for editing.
    let p = t.at(2, 1);
    double(&mut t, p);
    assert!(t.app().edit.is_some());
}

/// After a slow frame everything pressed meanwhile arrives at once. None of it may be lost.
#[test]
fn input_that_arrives_together() {
    use eframe::App as _;
    let mut t = T::new(Doc::blank());
    let key = |k| [true, false].map(|pressed| Event::Key { key: k, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
    let click = |pos| [true, false].map(|pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    let burst = |t: &mut T, events: Vec<Event>| {
        let ctx = t.0.ctx.clone();
        t.0.input_mut().events.extend(events);
        for _ in 0..40 {
            // The harness leaves out this call, which eframe makes before every frame.
            let mut raw = std::mem::take(t.0.input_mut());
            t.0.state_mut().raw_input_hook(&ctx, &mut raw);
            *t.0.input_mut() = raw;
            t.steps(1);
        }
    };
    let mut ev = vec![];
    for s in ["7", "8", "9"] {
        ev.push(Event::Text(s.into()));
        ev.push(Event::Text("0".into()));
        ev.extend(key(Key::Enter));
    }
    ev.extend(key(Key::Enter));
    ev.extend(key(Key::ArrowRight));
    burst(&mut t, ev);
    assert_eq!(((1..=4).map(|r| t.text(r, 1)).collect::<Vec<_>>(), t.sel()), (["70", "80", "90", ""].map(String::from).to_vec(), "B5".into()));

    // Two cells, clicked and typed into, with the pointer already elsewhere.
    let (a, b, far) = (t.at(3, 3), t.at(8, 4), t.at(12, 6));
    let mut ev = vec![Event::PointerMoved(a)];
    ev.extend(click(a));
    ev.push(Event::Text("x".into()));
    ev.push(Event::PointerMoved(b));
    ev.extend(click(b));
    ev.push(Event::PointerMoved(far));
    ev.push(Event::Text("y".into()));
    ev.extend(key(Key::Enter));
    burst(&mut t, ev);
    assert_eq!((t.text(3, 3).as_str(), t.text(8, 4).as_str(), t.sel().as_str()), ("x", "y", "D9"));
}

/// Restarting the desktop's input method on every frame held keys back on Wayland.
#[test]
fn editing_leaves_the_input_method_alone() {
    let mut t = T::new(Doc::blank());
    t.typ("a");
    t.steps(3);
    for _ in 0..5 {
        t.steps(1);
        let ime = t.0.output().platform_output.ime.expect("the editor takes text");
        assert!(!ime.should_interrupt_composition);
    }
}

#[test]
fn a_file_that_cannot_open_says_why() {
    let path = std::env::temp_dir().join(format!("hajjaj-broken-{}.xlsx", std::process::id()));
    std::fs::write(&path, b"PK, and then nothing like a workbook").unwrap();
    let e = Doc::open(&path).err().unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(e.starts_with("This file could not be opened: ") && e.contains("ip"), "{e}");
    let mut t = T::new(Doc::blank());
    let long = "This file could not be opened: internal error: index out of bounds: the len is 0 but the index is 0, while reading a workbook with a rather long story to tell about what went wrong (at ironcalc_base-0.9.1/src/expressions/parser/static_analysis.rs:1309)";
    t.0.state_mut().check(Err(long.into()));
    t.steps(3);
    let r = t.0.get_by_label(long).rect();
    assert!(r.left() >= 0.0 && r.right() <= 1360.0, "{r:?}");
    t.shot("long-error");
    t.0.state_mut().check(Err("Short one".into()));
    t.steps(3);
    t.shot("short-error");
}
