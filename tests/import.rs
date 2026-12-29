//! Files other programs write: valid, but not shaped like Excel's own. The importer
//! (vendor/ironcalc) has to open them, and has to say what is wrong when it can't.

use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use hajjaj_sheets::doc::Doc;
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

type Parts = Vec<(String, Vec<u8>)>;

fn zipped(parts: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut z = ZipWriter::new(Cursor::new(vec![]));
    for (name, data) in parts {
        z.start_file(name.as_str(), SimpleFileOptions::default()).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn open(name: &str, bytes: &[u8]) -> Result<Doc, String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/files");
    std::fs::create_dir_all(&dir).unwrap();
    let path: PathBuf = dir.join(format!("import-{name}.xlsx"));
    std::fs::write(&path, bytes).unwrap();
    let d = Doc::open(&path);
    std::fs::remove_file(&path).unwrap();
    d
}

/// A workbook as small as they come, with one sheet holding `sheet`.
fn small(sheet: &str) -> Parts {
    [
        ("_rels/.rels", format!(r#"<Relationships><Relationship Id="r" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#)),
        ("xl/workbook.xml", format!(r#"<workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets><sheet name="One" sheetId="1" r:id="a"/></sheets></workbook>"#)),
        ("xl/_rels/workbook.xml.rels", format!(r#"<Relationships><Relationship Id="a" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#)),
        ("xl/worksheets/sheet1.xml", format!(r#"<worksheet xmlns="{MAIN}" xmlns:r="{REL}">{sheet}</worksheet>"#)),
    ]
    .map(|(n, x)| (n.to_string(), x.into_bytes()))
    .into()
}
fn set(parts: &mut Parts, name: &str, xml: String) {
    parts.retain(|p| p.0 != name);
    parts.push((name.into(), xml.into_bytes()));
}
fn replace(parts: &mut Parts, name: &str, from: &str, to: &str) {
    let p = parts.iter_mut().find(|p| p.0 == name).unwrap();
    let t = String::from_utf8(p.1.clone()).unwrap();
    assert!(t.contains(from), "{from}");
    p.1 = t.replace(from, to).into_bytes();
}
/// Opens, saves and opens again: what was read must be fit to work with.
fn round(name: &str, parts: &Parts) -> Doc {
    let d = open(name, &zipped(parts)).unwrap();
    open(name, &d.to_xlsx().unwrap()).unwrap();
    d
}

const HI: &str = r#"<sheetData><row r="1"><c r="A1" s="1" t="inlineStr"><is><t>hi</t></is></c></row></sheetData>"#;

#[test]
fn every_part_of_the_styles_is_optional() {
    let whole = [
        "<fonts><font><b/></font><font><b val=\"0\"/><sz val=\"8.5\"/></font></fonts>",
        "<fills><fill/><fill/></fills>",
        "<borders><border/></borders>",
        "<cellStyleXfs><xf/></cellStyleXfs>",
        "<cellXfs><xf/><xf fontId=\"1\" fillId=\"1\"/></cellXfs>",
        "<cellStyles><cellStyle name=\"Normal\" xfId=\"0\"/></cellStyles>",
    ];
    let with = |inner: String| {
        let mut p = small(HI);
        set(&mut p, "xl/styles.xml", format!("<styleSheet xmlns=\"{MAIN}\">{inner}</styleSheet>"));
        p
    };
    round("no-styles", &small(HI));
    round("empty-styles", &with(String::new()));
    for i in 0..whole.len() {
        let rest: String = whole.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, s)| *s).collect();
        let d = round("styles", &with(rest));
        assert_eq!(d.text(0, 1, 1), "hi");
        d.style_of(0, 1, 1);
    }
    let f = round("styles", &with(whole.concat())).style_of(0, 1, 1).font;
    assert_eq!((f.b, f.sz), (false, 9));
    // Indexes that point nowhere, and colors that are none
    let bad = "<fonts><font><color rgb=\"أحمر\"/></font></fonts><cellXfs><xf/><xf numFmtId=\"-4\" fontId=\"9\" fillId=\"-1\" borderId=\"7\" xfId=\"5\"/></cellXfs>";
    round("bad-styles", &with(bad.into())).style_of(0, 1, 1);
}

#[test]
fn cells_need_not_say_where_they_are() {
    let d = round("no-refs", &small(r#"<sheetData><row><c><v>1</v></c><c><v>2</v></c></row><row/><row ht="40"><c t="n"/><c t="s"/><c><f>A1+B1</f></c></row></sheetData>"#));
    assert_eq!((d.text(0, 1, 1), d.text(0, 1, 2), d.text(0, 3, 3)), ("1".into(), "2".into(), "3".into()));
    assert!(d.is_empty(0, 3, 1) && d.is_empty(0, 3, 2));
    assert_eq!(d.ws(0).rows[0].r, 3);
}

#[test]
fn unusual_cells_are_read() {
    let d = round("cells", &small(r#"<sheetData><row r="1"><c r="A1" t="d"><v>2026-12-29</v></c><c r="B1" t="d"><v>2026-12-29T12:00:00Z</v></c><c r="C1"><f t="dataTable" ref="C1:C2" r1="A1"/><v>7</v></c></row></sheetData><mergeCells><mergeCell ref="A2:XFD1048576"/></mergeCells><hyperlinks><hyperlink ref="??" location="A1"/></hyperlinks>"#));
    assert_eq!((d.text(0, 1, 1), d.text(0, 1, 2), d.text(0, 1, 3)), ("46385".into(), "46385.5".into(), "7".into()));
    assert!(d.carry.lost.iter().any(|l| l.contains("data tables")));
}

#[test]
fn parts_may_be_anywhere() {
    let mut p = small(r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c></row></sheetData>"#);
    for part in &mut p {
        part.0 = part.0.replace("xl/worksheets/sheet1.xml", "Data\\First.xml").replace("workbook.xml", "book2.xml");
    }
    replace(&mut p, "_rels/.rels", "xl/workbook.xml", "/xl/book2.xml");
    replace(&mut p, "xl/_rels/book2.xml.rels", "worksheets/sheet1.xml", "../data/first.xml");
    replace(&mut p, "xl/_rels/book2.xml.rels", "</Relationships>", &format!(r#"<Relationship Id="s" Type="{REL}/sharedStrings" Target="./text.xml"/></Relationships>"#));
    set(&mut p, "xl/text.xml", "<sst><si><t>found</t></si></sst>".into());
    assert_eq!(round("places", &p).text(0, 1, 1), "found");
}

#[test]
fn notes_are_read_wherever_they_are() {
    let mut p = small(HI);
    let rel = |t: &str| format!(r#"<Relationships><Relationship Id="c" Type="{REL}/comments" Target="{t}"/></Relationships>"#);
    set(&mut p, "xl/comments1.xml", "<comments><commentList><comment ref=\"A1\"><text><t/><t>note</t></text></comment></commentList></comments>".into());
    for target in ["../comments1.xml", "/xl/comments1.xml"] {
        set(&mut p, "xl/worksheets/_rels/sheet1.xml.rels", rel(target));
        assert_eq!(open("notes", &zipped(&p)).unwrap().ws(0).comments[0].text, "note");
    }
    set(&mut p, "xl/worksheets/_rels/sheet1.xml.rels", rel("../gone.xml"));
    open("notes", &zipped(&p)).unwrap();
}

#[test]
fn sheet_names_and_other_kinds_of_sheets() {
    let mut p = small(r#"<sheetData><row r="1"><c r="A1"><f>1+1</f></c></row></sheetData>"#);
    replace(&mut p, "xl/workbook.xml", "<sheets>", r#"<sheets><sheet name="Chart" sheetId="7" r:id="c"/>"#);
    replace(&mut p, "xl/workbook.xml", "One", "Go! Now");
    replace(&mut p, "xl/workbook.xml", "</sheets>", r#"</sheets><definedNames><definedName name="a" localSheetId="0">1</definedName><definedName name="b" localSheetId="1">'Go! Now'!$A$1</definedName><definedName name="c" localSheetId="99">2</definedName></definedNames>"#);
    replace(&mut p, "xl/_rels/workbook.xml.rels", "</Relationships>", &format!(r#"<Relationship Id="c" Type="{REL}/chartsheet" Target="chartsheets/sheet1.xml"/></Relationships>"#));
    let d = round("sheets", &p);
    assert_eq!((d.sheet_count(), d.text(0, 1, 1)), (1, "2".into()));
}

#[test]
fn strict_files_open() {
    let mut p = small(HI);
    for part in &mut p {
        let t = String::from_utf8(part.1.clone()).unwrap();
        part.1 = t.replace(MAIN, "http://purl.oclc.org/ooxml/spreadsheetml/main").replace(REL, "http://purl.oclc.org/ooxml/officeDocument/relationships").into_bytes();
    }
    assert_eq!(round("strict", &p).text(0, 1, 1), "hi");
}

#[test]
fn errors_say_what_is_wrong() {
    let err = |bytes: &[u8]| open("errors", bytes).err().unwrap();
    assert!(err(b"").ends_with("the file is empty"));
    assert!(err(b"hello").ends_with("not an Excel workbook"));
    let old = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    assert!(err(&old).contains(".xls"));
    let locked: Vec<u8> = old.into_iter().chain("EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes)).collect();
    assert!(err(&locked).contains("password"));

    let mut p = small(HI);
    p.retain(|p| !p.0.contains("sheet1"));
    assert!(err(&zipped(&p)).contains("xl/worksheets/sheet1.xml is missing"), "{}", err(&zipped(&p)));
    let e = err(&zipped(&small("<sheetData><row></sheetData>")));
    assert!(e.contains("XML") && e.contains("xl/worksheets/sheet1.xml"), "{e}");
    let mut p = small(HI);
    replace(&mut p, "xl/workbook.xml", r#"<sheet name="One" sheetId="1" r:id="a"/>"#, "");
    assert!(err(&zipped(&p)).contains("no worksheets"));
}

/// Takes out every element and every attribute of a workbook, one at a time. The file may
/// then be refused, but opening it, or saving it once open, must not crash.
#[test]
fn nothing_missing_is_a_crash() {
    let file = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel.xlsx")).unwrap();
    let mut z = ZipArchive::new(Cursor::new(file)).unwrap();
    let mut parts: Parts = vec![];
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let mut data = vec![];
        f.read_to_end(&mut data).unwrap();
        parts.push((f.name().unwrap().to_string(), data));
    }
    let mut cuts: Vec<(usize, std::ops::Range<usize>)> = vec![];
    for (i, (name, data)) in parts.iter().enumerate() {
        if !(name.ends_with(".xml") || name.ends_with(".rels")) || ["theme", "drawings", "charts", "docProps"].iter().any(|s| name.contains(s)) {
            continue;
        }
        let text = std::str::from_utf8(data).unwrap();
        let Ok(d) = roxmltree::Document::parse(text) else { panic!("{name}") };
        for n in d.descendants().filter(|n| n.is_element()) {
            if n != d.root_element() {
                cuts.push((i, n.range()));
            }
            cuts.extend(n.attributes().map(|a| (i, a.range())));
        }
    }
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().min(8));
    let (parts, cuts) = (&parts, &cuts);
    let crashes: Vec<String> = std::thread::scope(|s| {
        let work: Vec<_> = (0..threads)
            .map(|t| {
                s.spawn(move || {
                    let mut bad = vec![];
                    for (i, range) in cuts.iter().skip(t).step_by(threads) {
                        let mut p = parts.clone();
                        let gone = p[*i].1.drain(range.clone()).collect::<Vec<u8>>();
                        let r = open(&format!("cut-{t}"), &zipped(&p)).and_then(|d| d.to_xlsx());
                        if let Err(e) = r {
                            if e.contains("internal error") {
                                bad.push(format!("{} without {}: {e}", p[*i].0, String::from_utf8_lossy(&gone)));
                            }
                        }
                    }
                    bad
                })
            })
            .collect();
        work.into_iter().flat_map(|w| w.join().unwrap()).collect()
    });
    assert!(cuts.len() > 500, "{}", cuts.len());
    assert!(crashes.is_empty(), "{} of {}:\n{}", crashes.len(), cuts.len(), crashes.join("\n"));
}
