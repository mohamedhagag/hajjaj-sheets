//! Carries the parts of an .xlsx package that the calculation engine does not model.
//!
//! IronCalc rewrites the whole package on export, so charts, images, comments, data
//! validation, page setup… would vanish on the first save. We collect those parts when a
//! file is opened and graft them back onto the exported package.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{Cursor, Read, Write};

use roxmltree::{Document, Node};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

const NS_MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS_PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// Order of the elements that follow `<sheetData>` in a worksheet (ECMA-376 §18.3.1.99).
const ORDER: &[&str] = &[
    "sheetCalcPr", "sheetProtection", "protectedRanges", "scenarios", "autoFilter", "sortState",
    "dataConsolidate", "customSheetViews", "mergeCells", "phoneticPr", "conditionalFormatting",
    "dataValidations", "hyperlinks", "printOptions", "pageMargins", "pageSetup", "headerFooter",
    "rowBreaks", "colBreaks", "customProperties", "cellWatches", "ignoredErrors", "smartTags",
    "drawing", "legacyDrawing", "legacyDrawingHF", "picture", "oleObjects", "controls",
    "webPublishItems", "tableParts", "extLst",
];

/// Worksheet elements we can copy verbatim.
const CARRIED: &[&str] = &[
    "sheetProtection", "dataValidations", "printOptions", "pageMargins", "pageSetup",
    "headerFooter", "rowBreaks", "colBreaks", "ignoredErrors", "drawing", "legacyDrawing",
];

/// Worksheet relationships we can copy together with everything they point at.
const CARRIED_RELS: &[&str] = &["/drawing", "/vmlDrawing", "/comments"];

fn rank(name: &str) -> usize {
    ORDER.iter().position(|n| *n == name).unwrap_or(ORDER.len())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AutoFilter {
    /// first row (header), first column, last row, last column; 1-based
    pub range: [i32; 4],
    /// column offset -> values that stay visible
    pub allowed: BTreeMap<i32, BTreeSet<String>>,
}

#[derive(Clone, Default)]
struct SheetCarry {
    fragments: Vec<(String, String)>,
    rels: Vec<(String, String, String)>, // id, type, target (absolute in package)
}

#[derive(Clone, Default)]
pub struct Carry {
    sheets: HashMap<String, SheetCarry>,
    parts: BTreeMap<String, Vec<u8>>,
    content_types: HashMap<String, String>,
    defaults: BTreeMap<String, String>,
    pub filters: HashMap<String, AutoFilter>,
    /// Sheets laid out right to left.
    pub rtl: BTreeSet<String>,
    /// Kept on save, but not drawn by this app.
    pub kept: Vec<String>,
    /// Style attributes the engine has no place for, by style number. The engine never
    /// renumbers styles, so these can be put back on save.
    pub styles: BTreeMap<i32, StyleExtra>,
    /// Will be missing from a saved file.
    pub lost: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StyleExtra {
    /// Alignment attributes: indent, textRotation, shrinkToFit, readingOrder…
    pub align: Vec<(String, String)>,
    /// The whole `<protection …/>` element.
    pub protection: Option<String>,
}

impl StyleExtra {
    pub fn get(&self, name: &str) -> Option<u32> {
        self.align.iter().find(|a| a.0 == name)?.1.parse().ok()
    }
}

fn style_extras(xml: &str) -> BTreeMap<i32, StyleExtra> {
    let mut out = BTreeMap::new();
    let Ok(d) = Document::parse(xml) else { return out };
    let Some(xfs) = d.descendants().find(|n| n.has_tag_name((NS_MAIN, "cellXfs"))) else { return out };
    for (i, xf) in xfs.children().filter(|n| n.is_element()).enumerate() {
        let mut e = StyleExtra::default();
        for n in xf.children().filter(|n| n.is_element()) {
            match n.tag_name().name() {
                "alignment" => {
                    e.align = n
                        .attributes()
                        .filter(|a| ["indent", "textRotation", "shrinkToFit", "readingOrder", "relativeIndent", "justifyLastLine"].contains(&a.name()) && a.value() != "0")
                        .map(|a| (a.name().to_string(), a.value().to_string()))
                        .collect();
                }
                "protection" => {
                    let a: String = n.attributes().map(|a| format!(" {}=\"{}\"", a.name(), escape(a.value()))).collect();
                    e.protection = Some(format!("<protection{a}/>"));
                }
                _ => {}
            }
        }
        if e != StyleExtra::default() {
            out.insert(i as i32, e);
        }
    }
    out
}

/// Puts the extras back into the exported stylesheet.
fn restore_styles(xml: &str, extras: &BTreeMap<i32, StyleExtra>) -> Option<String> {
    let start = xml.find("<cellXfs")?;
    let end = start + xml[start..].find("</cellXfs>")?;
    let mut parts = xml[start..end].split("<xf ");
    let mut out = String::from(&xml[..start]);
    out.push_str(parts.next()?);
    for (i, p) in parts.enumerate() {
        out.push_str("<xf ");
        let Some(e) = extras.get(&(i as i32)) else {
            out.push_str(p);
            continue;
        };
        let (attrs, body) = match p.strip_suffix("/>").filter(|a| !a.contains('>')) {
            Some(a) => (a, String::new()),
            None => {
                let (a, b) = p.split_once('>')?;
                (a, b.strip_suffix("</xf>")?.to_string())
            }
        };
        out.push_str(attrs);
        let add: String = e.align.iter().map(|(k, v)| format!(" {k}=\"{}\"", escape(v))).collect();
        let body = match (add.is_empty(), body.contains("<alignment")) {
            (true, _) => body,
            (_, true) => body.replacen("<alignment", &format!("<alignment{add}"), 1),
            _ => format!("<alignment{add}/>{body}"),
        };
        if !add.is_empty() && !attrs.contains("applyAlignment") {
            out.push_str(" applyAlignment=\"1\"");
        }
        if e.protection.is_some() {
            out.push_str(" applyProtection=\"1\"");
        }
        out.push('>');
        out.push_str(&body);
        out.push_str(e.protection.as_deref().unwrap_or(""));
        out.push_str("</xf>");
    }
    out.push_str(&xml[end..]);
    Some(out)
}

type Zip<'a> = ZipArchive<Cursor<&'a [u8]>>;

fn read(zip: &mut Zip, name: &str) -> Option<Vec<u8>> {
    let mut f = zip.by_name(name).ok()?;
    let mut v = Vec::new();
    f.read_to_end(&mut v).ok()?;
    Some(v)
}

fn read_text(zip: &mut Zip, name: &str) -> Option<String> {
    String::from_utf8(read(zip, name)?).ok().map(|s| s.trim_start_matches('\u{feff}').to_string())
}

fn resolve(base: &str, target: &str) -> String {
    if let Some(abs) = target.strip_prefix('/') {
        return abs.to_string();
    }
    let mut stack: Vec<&str> = base.split('/').collect();
    stack.pop();
    for p in target.split('/') {
        match p {
            ".." => {
                stack.pop();
            }
            "." | "" => {}
            p => stack.push(p),
        }
    }
    stack.join("/")
}

fn rels_path(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((d, f)) => format!("{d}/_rels/{f}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

struct Rel {
    id: String,
    kind: String,
    target: String,
    external: bool,
}

fn parse_rels(xml: &str, base: &str) -> Vec<Rel> {
    let Ok(doc) = Document::parse(xml) else { return vec![] };
    doc.descendants()
        .filter(|n| n.tag_name().name() == "Relationship")
        .map(|n| {
            let external = n.attribute("TargetMode") == Some("External");
            let t = n.attribute("Target").unwrap_or("");
            Rel {
                id: n.attribute("Id").unwrap_or("").into(),
                kind: n.attribute("Type").unwrap_or("").into(),
                target: if external { t.into() } else { resolve(base, t) },
                external,
            }
        })
        .collect()
}

pub fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\n' => o.push_str("&#10;"),
            c => o.push(c),
        }
    }
    o
}

/// Re-serialises an element using only the namespaces the exported sheet declares.
fn serialize(n: Node, out: &mut String) {
    let name = n.tag_name().name();
    out.push('<');
    out.push_str(name);
    for a in n.attributes() {
        match a.namespace() {
            None => out.push_str(&format!(" {}=\"{}\"", a.name(), escape(a.value()))),
            // Printer settings are not carried, so neither is their r:id.
            Some(NS_R) if name != "pageSetup" => {
                out.push_str(&format!(" r:{}=\"{}\"", a.name(), escape(&carried_id(a.value()))))
            }
            _ => {}
        }
    }
    out.push('>');
    for c in n.children() {
        if c.is_text() {
            out.push_str(&escape(c.text().unwrap_or("")));
        } else if c.is_element() && c.tag_name().namespace() == Some(NS_MAIN) {
            serialize(c, out);
        }
    }
    out.push_str(&format!("</{name}>"));
}

fn carried_id(id: &str) -> String {
    format!("carry_{id}")
}

fn sheet_view_tag(xml: &str) -> Option<std::ops::Range<usize>> {
    let end = xml.find("<sheetData").unwrap_or(xml.len());
    let a = xml[..end].find("<sheetView ")?;
    Some(a..a + xml[a..].find('>')?)
}

/// Splits a worksheet just after its cell data; the tail is small even for huge sheets.
fn split_tail(xml: &str) -> Option<(usize, usize)> {
    let end = xml.rfind("</worksheet>").or_else(|| xml.rfind("</x:worksheet>"))?;
    let start = if let Some(p) = xml.rfind("</sheetData>") {
        p + "</sheetData>".len()
    } else {
        let p = xml.rfind("<sheetData/>")?;
        p + "<sheetData/>".len()
    };
    (start <= end).then_some((start, end))
}

/// The worksheet's own open tag wrapped around the tail, so prefixes still resolve.
fn wrap_tail(xml: &str, (start, end): (usize, usize)) -> Option<(String, usize)> {
    let open = xml.find("<worksheet")?;
    let close = open + xml[open..].find('>')? + 1;
    let head = &xml[open..close];
    Some((format!("{head}{}</worksheet>", &xml[start..end]), head.len()))
}

/// Rewrites two valid things the importer misreads: absolute paths ("/xl/comments1.xml")
/// in sheet relationships, and empty cells typed as numbers, which it takes for zeros.
pub fn normalize(bytes: Vec<u8>) -> Vec<u8> {
    let fix = || -> Option<Vec<u8>> {
        let mut zip = ZipArchive::new(Cursor::new(&bytes[..])).ok()?;
        let names: Vec<String> = zip.file_names().flatten().map(|n| n.to_string()).collect();
        let mut new = std::collections::HashMap::new();
        for n in names.iter().filter(|n| n.starts_with("xl/worksheets/")) {
            let mut t = String::new();
            zip.by_name(n).ok()?.read_to_string(&mut t).ok()?;
            let pairs: &[(&str, &str)] = if n.ends_with(".rels") {
                &[("Target=\"/xl/", "Target=\"../"), ("Target='/xl/", "Target='../")]
            } else {
                &[(" t=\"n\"></c>", "></c>"), (" t=\"n\"/>", "/>"), (" t=\"n\" />", "/>")]
            };
            if pairs.iter().any(|p| t.contains(p.0)) {
                new.insert(n.clone(), pairs.iter().fold(t, |t, p| t.replace(p.0, p.1)));
            }
        }
        if new.is_empty() {
            return None;
        }
        let mut out = ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..zip.len() {
            let f = zip.by_index_raw(i).ok()?;
            let name = f.name().ok()?.to_string();
            match new.get(&name) {
                None => out.raw_copy_file(f).ok()?,
                Some(t) => {
                    out.start_file(name, SimpleFileOptions::default()).ok()?;
                    out.write_all(t.as_bytes()).ok()?;
                }
            }
        }
        Some(out.finish().ok()?.into_inner())
    };
    fix().unwrap_or(bytes)
}

pub fn parse_ref(r: &str) -> Option<[i32; 4]> {
    let one = |s: &str| -> Option<(i32, i32)> {
        let s = s.replace('$', "");
        let i = s.find(|c: char| c.is_ascii_digit())?;
        let col = ironcalc_base::expressions::utils::column_to_number(&s[..i]).ok()?;
        Some((s[i..].parse().ok()?, col))
    };
    let (a, b) = r.split_once(':').unwrap_or((r, r));
    let ((r1, c1), (r2, c2)) = (one(a)?, one(b)?);
    Some([r1, c1, r2, c2])
}

pub fn col_name(c: i32) -> String {
    ironcalc_base::expressions::utils::number_to_column(c).unwrap_or_default()
}

impl Carry {
    pub fn collect(bytes: &[u8]) -> Carry {
        let mut c = Carry::default();
        let Ok(mut zip) = ZipArchive::new(Cursor::new(bytes)) else { return c };
        let names: Vec<String> = zip.file_names().flatten().map(|n| n.to_string()).collect();
        let mut kept = BTreeSet::new();
        let mut lost = BTreeSet::new();

        for n in &names {
            let l = n.to_lowercase();
            if l.contains("vbaproject") {
                lost.insert("macros (VBA)");
            } else if l.contains("pivottables/") {
                lost.insert("pivot table definitions (their current values stay)");
            } else if l.contains("slicers/") || l.contains("timelines/") {
                lost.insert("slicers");
            } else if l.contains("externallinks/") {
                lost.insert("links to other workbooks");
            } else if l.contains("/tables/") {
                lost.insert("table objects (cell contents and direct formatting stay)");
            } else if l.contains("threadedcomments/") {
                lost.insert("comment threads (kept as plain notes)");
            } else if l.contains("chartsheets/") {
                lost.insert("chart-only sheets");
            }
        }

        if let Some(x) = read_text(&mut zip, "xl/styles.xml") {
            c.styles = style_extras(&x);
        }
        if let Some(ct) = read_text(&mut zip, "[Content_Types].xml") {
            if let Ok(d) = Document::parse(&ct) {
                for n in d.descendants() {
                    let t = n.attribute("ContentType").unwrap_or("").to_string();
                    match n.tag_name().name() {
                        "Override" => {
                            let p = n.attribute("PartName").unwrap_or("").trim_start_matches('/');
                            c.content_types.insert(p.to_string(), t);
                        }
                        "Default" => {
                            let e = n.attribute("Extension").unwrap_or("").to_lowercase();
                            c.defaults.insert(e, t);
                        }
                        _ => {}
                    }
                }
            }
        }

        let root = read_text(&mut zip, "_rels/.rels")
            .and_then(|x| {
                parse_rels(&x, "").into_iter().find(|r| r.kind.ends_with("/officeDocument"))
            })
            .map(|r| r.target)
            .unwrap_or_else(|| "xl/workbook.xml".into());
        let wb = read_text(&mut zip, &root).unwrap_or_default();
        let wb_rels: HashMap<String, Rel> = read_text(&mut zip, &rels_path(&root))
            .map(|x| parse_rels(&x, &root))
            .unwrap_or_default()
            .into_iter()
            .map(|r| (r.id.clone(), r))
            .collect();
        let mut sheets = vec![];
        if let Ok(d) = Document::parse(&wb) {
            for n in d.descendants().filter(|n| n.tag_name().name() == "sheet") {
                let id = n.attribute((NS_R, "id")).unwrap_or("");
                if let (Some(name), Some(rel)) = (n.attribute("name"), wb_rels.get(id)) {
                    sheets.push((name.to_string(), rel.target.clone()));
                }
            }
        }

        for (name, path) in sheets {
            let Some(xml) = read_text(&mut zip, &path) else { continue };
            if sheet_view_tag(&xml).is_some_and(|r| {
                let t = &xml[r];
                t.contains("rightToLeft=\"1\"") || t.contains("rightToLeft=\"true\"")
            }) {
                c.rtl.insert(name.clone());
            }
            let Some((tail, _)) = split_tail(&xml).and_then(|s| wrap_tail(&xml, s)) else {
                continue;
            };
            let Ok(doc) = Document::parse(&tail) else { continue };
            let mut sc = SheetCarry::default();
            for n in doc.root_element().children().filter(|n| n.is_element()) {
                let tag = n.tag_name().name();
                if tag == "autoFilter" {
                    if let Some(f) = parse_filter(n) {
                        c.filters.insert(name.clone(), f);
                    }
                    if n.descendants().any(|d| {
                        ["customFilters", "top10", "dynamicFilter", "colorFilter", "iconFilter", "dateGroupItem"]
                            .contains(&d.tag_name().name())
                    }) {
                        lost.insert("custom filter criteria (hidden rows stay hidden)");
                    }
                } else if CARRIED.contains(&tag) {
                    let mut s = String::new();
                    serialize(n, &mut s);
                    sc.fragments.push((tag.to_string(), s));
                    match tag {
                        "dataValidations" => {
                            kept.insert("data validation");
                        }
                        "sheetProtection" => {
                            kept.insert("sheet protection");
                        }
                        _ => {}
                    }
                } else if tag == "extLst" && tail.contains("sparklineGroup") {
                    lost.insert("sparklines");
                }
            }
            let rels = read_text(&mut zip, &rels_path(&path))
                .map(|x| parse_rels(&x, &path))
                .unwrap_or_default();
            for r in rels {
                if r.external || !CARRIED_RELS.iter().any(|k| r.kind.ends_with(k)) {
                    continue;
                }
                if r.kind.ends_with("/comments") {
                    kept.insert("comments");
                }
                c.take_part(&mut zip, &r.target, &mut kept);
                sc.rels.push((carried_id(&r.id), r.kind, r.target));
            }
            c.sheets.insert(name, sc);
        }
        c.kept = kept.into_iter().map(String::from).collect();
        c.lost = lost.into_iter().map(String::from).collect();
        c
    }

    fn take_part(&mut self, zip: &mut Zip, path: &str, kept: &mut BTreeSet<&'static str>) {
        if self.parts.contains_key(path) {
            return;
        }
        let Some(data) = read(zip, path) else { return };
        if path.contains("/charts/chart") {
            kept.insert("charts");
        } else if path.contains("/media/") {
            kept.insert("images");
        }
        self.parts.insert(path.to_string(), data);
        let rp = rels_path(path);
        if let Some(x) = read_text(zip, &rp) {
            for r in parse_rels(&x, path) {
                if !r.external {
                    self.take_part(zip, &r.target, kept);
                }
            }
            self.parts.insert(rp, x.into_bytes());
        }
    }

    /// A renamed sheet keeps its carried parts.
    pub fn rename(&mut self, old: &str, new: &str) {
        if let Some(s) = self.sheets.remove(old) {
            self.sheets.insert(new.to_string(), s);
        }
    }

    /// Grafts the carried parts and the live auto-filters onto an exported package.
    pub fn apply(
        &self,
        exported: Vec<u8>,
        sheet_names: &[String],
        filters: &HashMap<String, AutoFilter>,
        rtl: &BTreeSet<String>,
    ) -> Result<Vec<u8>, String> {
        let has = |n: &String| {
            filters.contains_key(n)
                || rtl.contains(n)
                || self.sheets.get(n).is_some_and(|s| !s.fragments.is_empty() || !s.rels.is_empty())
        };
        if !sheet_names.iter().any(has) && self.styles.is_empty() {
            return Ok(exported);
        }
        let err = |e: &dyn std::fmt::Display| format!("Could not finish the file: {e}");
        let mut zin = ZipArchive::new(Cursor::new(&exported[..])).map_err(|e| err(&e))?;
        let mut out = ZipWriter::new(Cursor::new(Vec::with_capacity(exported.len())));
        let opt = SimpleFileOptions::default();

        // Parts reachable from the sheets that still exist.
        let mut wanted = BTreeSet::new();
        for s in sheet_names.iter().filter_map(|n| self.sheets.get(n)) {
            for (_, _, t) in &s.rels {
                self.reach(t, &mut wanted);
            }
        }
        let mut replaced: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        if !self.styles.is_empty() {
            let new = read_text(&mut zin, "xl/styles.xml").and_then(|x| restore_styles(&x, &self.styles));
            if let Some(x) = new.filter(|x| Document::parse(x).is_ok()) {
                replaced.insert("xl/styles.xml".into(), x.into_bytes());
            }
        }
        for (i, name) in sheet_names.iter().enumerate() {
            let empty = SheetCarry::default();
            let sc = self.sheets.get(name).unwrap_or(&empty);
            let mut frags = sc.fragments.clone();
            if let Some(f) = filters.get(name) {
                frags.push(("autoFilter".into(), filter_xml(f)));
            }
            let is_rtl = rtl.contains(name);
            if frags.is_empty() && sc.rels.is_empty() && !is_rtl {
                continue;
            }
            let path = format!("xl/worksheets/sheet{}.xml", i + 1);
            let xml = read_text(&mut zin, &path).ok_or("The exported sheet is unreadable")?;
            let mut xml = insert_fragments(&xml, frags)?;
            if is_rtl {
                let tag = sheet_view_tag(&xml).ok_or("The exported sheet has no view")?;
                xml.insert_str(tag.start + "<sheetView".len(), " rightToLeft=\"1\"");
            }
            replaced.insert(path.clone(), xml.into_bytes());
            if !sc.rels.is_empty() {
                let rp = rels_path(&path);
                let mut body = String::new();
                for (id, kind, target) in &sc.rels {
                    body.push_str(&format!(
                        "<Relationship Id=\"{}\" Type=\"{}\" Target=\"/{}\"/>",
                        escape(id), escape(kind), escape(target)
                    ));
                }
                let xml = match read_text(&mut zin, &rp) {
                    Some(x) => x.replace("</Relationships>", &format!("{body}</Relationships>")),
                    None => format!(
                        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"{NS_PKG_REL}\">{body}</Relationships>"
                    ),
                };
                replaced.insert(rp, xml.into_bytes());
            }
        }

        let ct = read_text(&mut zin, "[Content_Types].xml").ok_or("Missing content types")?;
        let mut defaults = String::new();
        let mut overrides = String::new();
        let mut seen = BTreeSet::new();
        for p in &wanted {
            if let Some(t) = self.content_types.get(p) {
                overrides.push_str(&format!(
                    "<Override PartName=\"/{}\" ContentType=\"{}\"/>", escape(p), escape(t)
                ));
            } else if let Some((_, e)) = p.rsplit_once('.') {
                let e = e.to_lowercase();
                if let Some(t) = self.defaults.get(&e) {
                    if seen.insert(e.clone()) && !ct.contains(&format!("Extension=\"{e}\"")) {
                        defaults.push_str(&format!(
                            "<Default Extension=\"{e}\" ContentType=\"{}\"/>", escape(t)
                        ));
                    }
                }
            }
        }
        let ct = ct.replace("</Types>", &format!("{defaults}{overrides}</Types>"));
        replaced.insert("[Content_Types].xml".into(), ct.into_bytes());

        for i in 0..zin.len() {
            let f = zin.by_index_raw(i).map_err(|e| err(&e))?;
            let n = f.name().map_err(|e| err(&e))?.to_string();
            if let Some(data) = replaced.remove(&n) {
                drop(f);
                out.start_file(&n, opt).map_err(|e| err(&e))?;
                out.write_all(&data).map_err(|e| err(&e))?;
            } else {
                out.raw_copy_file(f).map_err(|e| err(&e))?;
            }
        }
        for (n, data) in replaced {
            out.start_file(&n, opt).map_err(|e| err(&e))?;
            out.write_all(&data).map_err(|e| err(&e))?;
        }
        for p in &wanted {
            for q in [p.clone(), rels_path(p)] {
                if let Some(data) = self.parts.get(&q) {
                    out.start_file(&q, opt).map_err(|e| err(&e))?;
                    out.write_all(data).map_err(|e| err(&e))?;
                }
            }
        }
        Ok(out.finish().map_err(|e| err(&e))?.into_inner())
    }

    fn reach(&self, path: &str, seen: &mut BTreeSet<String>) {
        if !self.parts.contains_key(path) || !seen.insert(path.to_string()) {
            return;
        }
        if let Some(x) = self.parts.get(&rels_path(path)).and_then(|b| std::str::from_utf8(b).ok()) {
            for r in parse_rels(x, path).into_iter().filter(|r| !r.external) {
                self.reach(&r.target, seen);
            }
        }
    }
}

fn insert_fragments(xml: &str, mut frags: Vec<(String, String)>) -> Result<String, String> {
    let bad = "The exported sheet has an unexpected layout";
    let span = split_tail(xml).ok_or(bad)?;
    let (tail, head_len) = wrap_tail(xml, span).ok_or(bad)?;
    let doc = Document::parse(&tail).map_err(|e| e.to_string())?;
    let mut items: Vec<(usize, String)> = doc
        .root_element()
        .children()
        .filter(|n| n.is_element())
        .map(|n| (rank(n.tag_name().name()), tail[n.range()].to_string()))
        .collect();
    debug_assert!(head_len > 0);
    items.extend(frags.drain(..).map(|(n, s)| (rank(&n), s)));
    items.sort_by_key(|(r, _)| *r); // stable: repeated elements keep their order
    let body: String = items.into_iter().map(|(_, s)| s).collect();
    Ok(format!("{}{}{}", &xml[..span.0], body, &xml[span.1..]))
}

fn parse_filter(n: Node) -> Option<AutoFilter> {
    let mut f = AutoFilter { range: parse_ref(n.attribute("ref")?)?, ..Default::default() };
    for fc in n.children().filter(|c| c.tag_name().name() == "filterColumn") {
        let Some(id) = fc.attribute("colId").and_then(|v| v.parse().ok()) else { continue };
        let Some(fs) = fc.children().find(|c| c.tag_name().name() == "filters") else { continue };
        let mut set: BTreeSet<String> = fs
            .children()
            .filter(|c| c.tag_name().name() == "filter")
            .filter_map(|c| c.attribute("val").map(String::from))
            .collect();
        if fs.attribute("blank").is_some_and(|b| b == "1" || b == "true") {
            set.insert(String::new());
        }
        if !set.is_empty() {
            f.allowed.insert(id, set);
        }
    }
    Some(f)
}

fn filter_xml(f: &AutoFilter) -> String {
    let [r1, c1, r2, c2] = f.range;
    let mut s = format!("<autoFilter ref=\"{}{r1}:{}{r2}\">", col_name(c1), col_name(c2));
    for (id, vals) in &f.allowed {
        let blank = if vals.contains("") { " blank=\"1\"" } else { "" };
        s.push_str(&format!("<filterColumn colId=\"{id}\"><filters{blank}>"));
        for v in vals.iter().filter(|v| !v.is_empty()) {
            s.push_str(&format!("<filter val=\"{}\"/>", escape(v)));
        }
        s.push_str("</filters></filterColumn>");
    }
    s.push_str("</autoFilter>");
    s
}
