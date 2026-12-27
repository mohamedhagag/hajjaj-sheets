//! Reading and writing real files. Saved copies land in target/files, where
//! tests/verify.py checks them with other programs.

use std::path::{Path, PathBuf};

use hajjaj_sheets::doc::{Doc, PasteKind, Series};

fn out(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/files");
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}
fn fixture() -> Doc {
    Doc::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel.xlsx")).unwrap()
}
fn blank(rows: &[&[&str]]) -> Doc {
    let mut d = Doc::blank();
    for (i, r) in rows.iter().enumerate() {
        for (j, v) in r.iter().enumerate() {
            d.set(0, i as i32 + 1, j as i32 + 1, v).unwrap();
        }
    }
    d
}
fn col(d: &Doc, c: i32, rows: std::ops::RangeInclusive<i32>) -> Vec<String> {
    rows.map(|r| d.text(0, r, c)).collect()
}

fn check_fixture(d: &Doc) {
    assert_eq!(d.sheet_count(), 4);
    assert_eq!(d.ws(0).name, "Data & more");
    assert_eq!(d.text(0, 1, 7), "577.5");
    assert_eq!(d.text(0, 2, 7), "13.5");
    assert_eq!(d.text(0, 3, 7), "82.5");
    assert_eq!(d.text(0, 4, 7), "2026-01-01");
    assert_eq!(d.text(0, 2, 3), "1.50 SAR");
    assert_eq!(d.text(0, 2, 5), "01/01/2026");
    assert_eq!(d.text(1, 2, 1), "577.5");
    assert_eq!(d.text(2, 1, 4), "3");
    assert_eq!(d.ws(0).merged_cells.len(), 1);
    let s = d.style_of(0, 1, 1);
    assert!(s.font.b && s.font.name == "Arial" && s.font.sz == 14, "{s:?}");
    assert!(d.rtl.contains(&d.ws(1).sheet_id) && !d.rtl.contains(&d.ws(0).sheet_id));
    assert_eq!(d.filters[&d.ws(0).sheet_id].range, [1, 1, 11, 5]);
    assert!(!d.visible(3));
}

#[test]
fn excel_file_survives_open_and_save() {
    let mut d = fixture();
    check_fixture(&d);
    println!("kept {:?}\nlost {:?}", d.carry.kept, d.carry.lost);
    for k in ["charts", "images", "comments", "data validation"] {
        assert!(d.carry.kept.iter().any(|x| x == k), "{k}");
    }
    d.set(0, 2, 2, "100").unwrap();
    d.loss_accepted = true;
    let p = out("excel_saved.xlsx");
    d.save(&p).unwrap();
    assert!(!d.dirty());
    d.step(true);
    assert!(d.dirty());
    d.save(&p).unwrap();
    check_fixture(&Doc::open(&p).unwrap());
}

#[test]
fn sample_survives_open_and_save() {
    let mut d = Doc::sample();
    let p = out("sample.xlsx");
    d.save(&p).unwrap();
    let e = Doc::open(&p).unwrap();
    assert_eq!(e.text(0, 13, 7), "$1,492,550");
    assert_eq!(e.text(0, 15, 3), "Sara Nasser");
    assert_eq!(e.text(1, 12, 5), d.text(1, 12, 5));
    assert!(e.rtl.contains(&e.ws(1).sheet_id));
    assert_eq!(e.filters.len(), 1);
}

#[test]
fn csv_round_trip() {
    let p = out("a.csv");
    std::fs::write(&p, "name,n\n\"a, \"\"b\"\"\",3\nعربي,4.5\n").unwrap();
    let mut d = Doc::open(&p).unwrap();
    assert_eq!(col(&d, 1, 1..=3), ["name", "a, \"b\"", "عربي"]);
    d.set(0, 4, 2, "=SUM(B2:B3)").unwrap();
    d.loss_accepted = true;
    d.save(&p).unwrap();
    let t = std::fs::read_to_string(&p).unwrap();
    assert!(t.contains("\"a, \"\"b\"\"\",3") && t.contains(",7.5"), "{t}");
}

#[test]
fn legacy_formats_open() {
    for f in ["legacy.xls", "legacy.ods"] {
        let p = out(f);
        if p.exists() {
            let d = Doc::open(&p).unwrap();
            assert_eq!(d.text(0, 1, 7), "577.5", "{f}");
            assert_eq!(d.text(1, 1, 1), "مرحبا", "{f}");
        } else {
            println!("skipped {f}: run tests/verify.py first");
        }
    }
}

#[test]
fn each_action_is_one_undo_step() {
    let mut d = blank(&[&["b", "2"], &["a", "1"], &["b", "2"], &["c", "=B1+1"]]);
    type A = Box<dyn Fn(&mut Doc)>;
    let acts: Vec<(&str, A)> = vec![
        ("sort", Box::new(|d| d.sort(0, [1, 1, 4, 2], &[(1, false)]).unwrap())),
        ("dedupe", Box::new(|d| assert_eq!(d.remove_duplicates(0, [1, 1, 4, 2], false).unwrap(), 1))),
        ("slide", Box::new(|d| d.slide(0, [2, 1, 2, 1], true, true).unwrap())),
        ("fill", Box::new(|d| d.fill(0, [1, 1, 4, 2], true).unwrap())),
        ("series", Box::new(|d| d.series(0, [1, 2, 4, 2], Series::Linear, 5.0, None).unwrap())),
        ("autofill", Box::new(|d| d.autofill(0, [1, 1, 4, 2], [1, 1, 9, 2]).unwrap())),
        ("insert", Box::new(|d| d.insert(0, true, 2, 3).unwrap())),
        ("delete", Box::new(|d| d.delete(0, false, 1, 1).unwrap())),
        ("filter", Box::new(|d| d.toggle_filter(0, [1, 1, 4, 2]).unwrap())),
        ("styles", Box::new(|d| d.styles(0, [1, 1, 4, 2], &[("font.b", "true"), ("font.i", "true")]).unwrap())),
        ("paste", Box::new(|d| {
            let c = d.copy(0, [1, 1, 4, 2], true);
            d.paste(&c, 0, [10, 4, 10, 4], PasteKind::All).unwrap();
        })),
        ("text", Box::new(|d| { d.paste_text(0, 7, 1, "x\ty\nz").unwrap(); })),
    ];
    let snap = |d: &Doc| -> Vec<String> { (1..15).flat_map(|r| (1..7).map(move |c| (r, c))).map(|(r, c)| format!("{}|{}", d.content(0, r, c), d.style_of(0, r, c).font.b)).collect() };
    for (n, a) in acts {
        let (before, depth) = (snap(&d), d.undo_depth());
        a(&mut d);
        let after = snap(&d);
        assert_eq!(d.undo_depth(), depth + 1, "{n}");
        d.step(true);
        assert_eq!(snap(&d), before, "{n}: undo");
        d.step(false);
        assert_eq!(snap(&d), after, "{n}: redo");
        d.step(true);
        assert_eq!(snap(&d), before, "{n}: undo again");
    }
}

#[test]
fn sort_series_dedupe_results() {
    let mut d = blank(&[&["10", "x"], &["9", "y"], &["b", "z"], &["", "e"], &["A", "w"], &["9", "y"]]);
    d.sort(0, [1, 1, 6, 2], &[(1, true)]).unwrap();
    assert_eq!(col(&d, 1, 1..=6), ["9", "9", "10", "A", "b", ""]);
    assert_eq!(col(&d, 2, 1..=6), ["y", "y", "x", "w", "z", "e"]);
    assert_eq!(d.remove_duplicates(0, [1, 1, 6, 2], false).unwrap(), 1);
    assert_eq!(col(&d, 1, 1..=3), ["9", "10", "A"]);
    let mut d = blank(&[&["2026-01-30", "3", "2026-01-31"]]);
    d.series(0, [1, 1, 4, 1], Series::Weekday, 1.0, None).unwrap();
    assert_eq!(col(&d, 1, 1..=4), ["2026-01-30", "2026-02-02", "2026-02-03", "2026-02-04"]);
    d.series(0, [1, 2, 5, 2], Series::Growth, 2.0, Some(12.0)).unwrap();
    assert_eq!(col(&d, 2, 1..=5), ["3", "6", "12", "", ""]);
    d.series(0, [1, 3, 3, 3], Series::Month, 1.0, None).unwrap();
    assert_eq!(col(&d, 3, 1..=3), ["2026-01-31", "2026-02-28", "2026-03-31"]);
}

#[test]
fn sorting_keeps_row_formulas_right() {
    let mut d = blank(&[&["3", "=A1*2"], &["1", "=A2*2"], &["2", "=A3*2"]]);
    d.sort(0, [1, 1, 3, 2], &[(1, true)]).unwrap();
    assert_eq!(col(&d, 2, 1..=3), ["2", "4", "6"]);
    assert_eq!(d.content(0, 1, 2), "=A1*2");
}

#[test]
fn quick_and_careful_sorts_agree() {
    let rows: &[&[&str]] = &[&["b", "'007", "TRUE", "=A1&B1"], &["a", "1.5", "", "=SUM(B$1:B2)"], &["c\nd", "50%", "x\ty", "\"q\""], &["", "2026-01-02", "https", "=1/0"]];
    let run = |styled: bool| {
        let mut d = blank(rows);
        // Give each column one format, then in one run break that in a single cell.
        for c in 1..=4 {
            d.style(0, [1, c, 4, c], "num_fmt", if c == 2 { "0.00" } else { "general" }).unwrap();
        }
        if styled {
            d.style(0, [2, 1, 2, 1], "font.i", "true").unwrap();
        }
        d.sort(0, [1, 1, 4, 4], &[(1, true)]).unwrap();
        (1..=4).flat_map(|r| (1..=4).map(move |c| (r, c))).map(|(r, c)| (d.content(0, r, c), d.text(0, r, c), d.style_of(0, r, c).num_fmt, format!("{:?}", d.kind(0, r, c)))).collect::<Vec<_>>()
    };
    assert_eq!(run(false), run(true));
}

/// Prints timings; run with `cargo test --release --test files speed -- --ignored --nocapture`.
#[test]
#[ignore]
fn speed() {
    use std::time::Instant;
    let (rows, cols) = (50_000, 10);
    let mut csv = String::new();
    for r in 0..rows {
        let v: Vec<String> = (0..cols).map(|c| ((r * 7 + c * 13) % 1000).to_string()).collect();
        csv += &(v.join(",") + "\n");
    }
    let p = out("big.csv");
    std::fs::write(&p, csv).unwrap();
    let t = Instant::now();
    let mut d = Doc::open(&p).unwrap();
    println!("open csv, {} cells: {:?}", rows * cols, t.elapsed());
    let t = Instant::now();
    d.set(0, 1, 12, "=SUM(A1:J1)").unwrap();
    println!("type a formula: {:?}", t.elapsed());
    let t = Instant::now();
    d.autofill(0, [1, 12, 1, 12], [1, 12, 20_000, 12]).unwrap();
    println!("fill 20,000 formulas: {:?}", t.elapsed());
    let t = Instant::now();
    d.set(0, 1, 1, "5").unwrap();
    println!("edit with 20,000 formulas: {:?}", t.elapsed());
    d.loss_accepted = true;
    let p = out("big.xlsx");
    let t = Instant::now();
    d.save(&p).unwrap();
    println!("save xlsx: {:?}", t.elapsed());
    let t = Instant::now();
    let mut d = Doc::open(&p).unwrap();
    println!("open xlsx: {:?}", t.elapsed());
    let t = Instant::now();
    d.sort(0, [1, 1, rows, 10], &[(1, true)]).unwrap();
    println!("sort {rows} rows: {:?}", t.elapsed());
}

/// `cargo test --test files sort_speed -- --ignored --nocapture`
#[test]
#[ignore]
fn sort_speed() {
    let mut d = Doc::open(&out("big.xlsx")).expect("run `speed` first");
    let r = [1, 1, 10_000, 10];
    let time = |n: &str, f: &mut dyn FnMut()| {
        let t = std::time::Instant::now();
        f();
        println!("{n}: {:?}", t.elapsed());
    };
    time("read cells", &mut || {
        std::hint::black_box((1..=r[2]).map(|x| (1..=10).map(|c| d.cell(0, x, c).text.len()).sum::<usize>()).sum::<usize>());
    });
    let clip = d.copy(0, r, false);
    let cells = clip.cells.clone();
    time("write cells", &mut || d.tx(|t| Doc::write_cells(t, 0, cells.clone())).unwrap());
    time("sort 10,000 rows", &mut || d.sort(0, r, &[(1, true)]).unwrap());
    time("sort 50,000 rows", &mut || d.sort(0, [1, 1, 50_000, 10], &[(2, true)]).unwrap());
}

#[test]
fn halves_round_up_like_excel() {
    let mut d = blank(&[&["57912.5", "1.0185", "-2.5", "2.675", "0.125", "0.1005", "0.995", "0.1249"]]);
    for (c, f) in [(1, "$#,##0"), (2, "0.0%"), (3, "0"), (4, "0.00"), (5, "0.00"), (6, "0.000"), (7, "0%"), (8, "0.00")] {
        d.style(0, [1, c, 1, c], "num_fmt", f).unwrap();
    }
    let got: Vec<String> = (1..=8).map(|c| d.text(0, 1, c)).collect();
    assert_eq!(got, ["$57,913", "101.9%", "-3", "2.68", "0.13", "0.101", "100%", "0.12"]);
    use hajjaj_sheets::doc::show_number as f;
    for (n, fmt, want) in [
        (-1234.565, "#,##0.00;(#,##0.00)", "(1,234.57)"),
        (0.5, "h:mm", "12:00"),
        (46023.75, "yyyy-mm-dd hh:mm", "2026-01-01 18:00"),
        (12.5, "0 \"SAR\"", "13 SAR"),
        (1.005, "0.00", "1.01"),
        (0.1 + 0.2, "0.0000", "0.3000"),
        (99.995, "0.00", "100.00"),
    ] {
        assert_eq!(f(n, fmt).text, want, "{n} as {fmt}");
    }
    d.set(0, 2, 1, "=ROUND(2.5,0)&ROUND(2.675,2)&ROUND(-2.5,0)").unwrap();
    assert_eq!(d.text(0, 2, 1), "32.68-3");
}
