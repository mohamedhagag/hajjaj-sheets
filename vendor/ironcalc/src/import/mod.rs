mod conditional_formatting;
mod metadata;
pub(crate) mod shared_strings;
mod sheet_data;
mod styles;
mod tables;
mod theme;
mod util;
mod workbook;
mod worksheets;
mod xml;

use std::{
    collections::HashMap,
    fs,
    io::{BufReader, Cursor, Read},
};

use ironcalc_base::{
    expressions::{
        parser::{new_parser_english, stringify::to_english_string},
        types::CellReferenceRC,
    },
    types::{Metadata, Workbook, WorkbookSettings},
    Model,
};

use crate::error::XlsxError;

use shared_strings::{read_shared_strings, SharedStringTable};

use metadata::load_metadata;
use styles::load_styles;
use util::{find_part, get_attribute, read_part, resolve_target};
use workbook::load_workbook;
use worksheets::{load_sheets, Relationship};

/// The relationships of the part `source` by their id, the targets that are
/// parts of the package as full paths. The package itself is the part "".
fn load_relationships<R: Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    source: &str,
) -> Result<HashMap<String, Relationship>, XlsxError> {
    let (folder, name) = source.rsplit_once('/').unwrap_or(("", source));
    let path = resolve_target("", &format!("{folder}/_rels/{name}.rels"));
    let mut rels = HashMap::new();
    if find_part(archive, &path).is_none() {
        return Ok(rels);
    }
    let doc = read_part(archive, &path)?;
    for node in doc.descendants().filter(|n| n.has_tag_name("Relationship")) {
        let rel_type = get_attribute(node, "Type")?.to_string();
        let target = get_attribute(node, "Target")?;
        let is_part =
            node.attribute("TargetMode") != Some("External") && !rel_type.ends_with("/hyperlink");
        rels.insert(
            get_attribute(node, "Id")?.to_string(),
            Relationship {
                rel_type,
                target: if is_part {
                    resolve_target(source, target)
                } else {
                    target.to_string()
                },
            },
        );
    }
    Ok(rels)
}

fn find_target(rels: &HashMap<String, Relationship>, kind: &str) -> Option<String> {
    rels.values()
        .find(|r| r.rel_type.ends_with(kind))
        .map(|r| r.target.clone())
}

// FIXME: This is a bit of a HACK. We basically re-parse all the defined names assuming the context is `A1`
// and there is no tables or defined names.
fn reparse_formula_hack(formula: &str, worksheets: &[String]) -> Result<String, XlsxError> {
    let defined_names = Vec::new();
    let tables = HashMap::new();
    let mut parser = new_parser_english(worksheets.to_owned(), defined_names, tables);
    let cell_reference = CellReferenceRC {
        sheet: worksheets[0].clone(),
        column: 1,
        row: 1,
    };
    let t = parser.parse(formula, &cell_reference);

    Ok(to_english_string(&t, &cell_reference))
}

fn load_xlsx_from_reader<R: Read + std::io::Seek>(
    name: String,
    reader: R,
    locale: &str,
    tz: &str,
) -> Result<Workbook, XlsxError> {
    let mut archive = zip::ZipArchive::new(reader)?;

    let package = load_relationships(&mut archive, "")?;
    let workbook_path =
        find_target(&package, "/officeDocument").unwrap_or_else(|| "xl/workbook.xml".to_string());
    let mut workbook = load_workbook(&mut archive, &workbook_path)?;
    let rels = load_relationships(&mut archive, &workbook_path)?;

    // Only worksheets are read. Sheets of other kinds (a chart on a sheet of
    // its own) are left out here, before anything counts the sheets, and with
    // them the names that belong to them.
    for sheet in &workbook.worksheets {
        if !rels.contains_key(&sheet.id) {
            return Err(XlsxError::Xml(format!(
                "The sheet \"{}\" points to a part that is not listed (in {workbook_path})",
                sheet.name
            )));
        }
    }
    workbook.worksheets.retain(|sheet| {
        rels.get(&sheet.id)
            .is_some_and(|rel| rel.rel_type.ends_with("/worksheet"))
    });
    if workbook.worksheets.is_empty() {
        return Err(XlsxError::Workbook(
            "The workbook has no worksheets".to_string(),
        ));
    }
    let sheet_ids: Vec<u32> = workbook.worksheets.iter().map(|s| s.sheet_id).collect();
    workbook
        .defined_names
        .retain(|dn| dn.sheet_id.is_none_or(|id| sheet_ids.contains(&id)));

    let strings_path = find_target(&rels, "/sharedStrings")
        .unwrap_or_else(|| resolve_target(&workbook_path, "sharedStrings.xml"));
    let mut shared_strings =
        SharedStringTable::new(read_shared_strings(&mut archive, &strings_path)?);
    let theme_path = find_target(&rels, "/theme");
    let theme = theme::load(&mut archive, theme_path.as_deref());
    let styles_path = find_target(&rels, "/styles")
        .unwrap_or_else(|| resolve_target(&workbook_path, "styles.xml"));
    let mut tables = HashMap::new();
    // Styles must be loaded before the worksheets: conditional-formatting rules
    // stored in x14 `extLst` extensions carry inline `<x14:dxf>` formats that we
    // append to `styles.dxfs`, referencing them back by index from the rule.
    let mut styles = load_styles(&mut archive, &theme, &styles_path)?;
    let worksheets = load_sheets(
        &mut archive,
        &rels,
        &workbook,
        &mut tables,
        &mut shared_strings,
        &theme,
        &mut styles.dxfs,
        styles.cell_xfs.len(),
    )?;
    // reparse formulas in defined names, since they may refer to sheets and tables that have been loaded
    let worksheet_names = worksheets
        .iter()
        .map(|s| s.name.clone())
        .collect::<Vec<_>>();
    for dn in &mut workbook.defined_names {
        dn.formula = reparse_formula_hack(&dn.formula, &worksheet_names)?;
    }
    let metadata = match load_metadata(&mut archive) {
        Ok(metadata) => metadata,
        Err(_) => {
            // In case there is no metadata, add some
            Metadata {
                application: "Unknown application".to_string(),
                app_version: "".to_string(),
                creator: "".to_string(),
                last_modified_by: "".to_string(),
                created: "".to_string(),
                last_modified: "".to_string(),
            }
        }
    };
    Ok(Workbook {
        shared_strings: shared_strings.into_strings(),
        defined_names: workbook.defined_names,
        worksheets,
        styles,
        name,
        settings: WorkbookSettings {
            tz: tz.to_string(),
            locale: locale.to_string(),
        },
        metadata,
        tables,
        theme,
    })
}

// Imports a file from disk into an internal representation
fn load_from_excel(file_name: &str, locale: &str, tz: &str) -> Result<Workbook, XlsxError> {
    let file_path = std::path::Path::new(file_name);
    let file = fs::File::open(file_path)?;
    let reader = BufReader::new(file);
    let name = file_path
        .file_stem()
        .ok_or_else(|| XlsxError::IO("Could not extract workbook name".to_string()))?
        .to_string_lossy()
        .to_string();
    load_xlsx_from_reader(name, reader, locale, tz)
}

/// Loads a [Workbook] from the bytes of an xlsx file.
/// This is useful, for instance, when bytes are transferred over the network
pub fn load_from_xlsx_bytes(
    bytes: &[u8],
    name: &str,
    locale: &str,
    tz: &str,
) -> Result<Workbook, XlsxError> {
    let cursor = Cursor::new(bytes);
    let reader = BufReader::new(cursor);
    load_xlsx_from_reader(name.to_string(), reader, locale, tz)
}

/// Loads a [Model] from an xlsx file
pub fn load_from_xlsx<'a>(
    file_name: &str,
    locale: &str,
    tz: &str,
    language: &'a str,
) -> Result<Model<'a>, XlsxError> {
    let workbook = load_from_excel(file_name, locale, tz)?;
    Model::from_workbook(workbook, language).map_err(XlsxError::Workbook)
}

/// Loads a [Model] from an `ic` file (a file in the IronCalc internal representation)
pub fn load_from_icalc<'a>(file_name: &str, language_id: &'a str) -> Result<Model<'a>, XlsxError> {
    let contents = fs::read(file_name)
        .map_err(|e| XlsxError::IO(format!("Could not extract workbook name: {e}")))?;
    let workbook: Workbook = bitcode::decode(&contents)
        .map_err(|e| XlsxError::IO(format!("Failed to decode file: {e}")))?;
    Model::from_workbook(workbook, language_id).map_err(XlsxError::Workbook)
}

#[cfg(test)]
mod zip_input_tests {
    use super::{load_from_xlsx_bytes, XlsxError};

    #[test]
    fn malformed_zip_inputs_remain_zip_errors() {
        for bytes in [b"".as_slice(), b"not a ZIP archive", b"PK\x03\x04"] {
            let result = load_from_xlsx_bytes(bytes, "invalid", "en", "UTC");
            assert!(matches!(result, Err(XlsxError::Zip(_))));
        }
    }
}
