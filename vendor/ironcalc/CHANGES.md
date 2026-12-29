# ironcalc 0.9.1, patched

The source of [ironcalc](https://crates.io/crates/ironcalc) 0.9.1 (MIT or Apache-2.0) without
its tests, examples and binaries. Only `src/import` is changed; `src/lib.rs` lost the examples
in its documentation. Drop this folder, and `[patch.crates-io]` in the main `Cargo.toml`, once a
release opens everything in `tests/import.rs`.

Crashed:
- a style sheet without `fonts`, `fills`, `borders`, `cellStyleXfs`, `cellStyles` or `cellXfs`,
  and styles that point to records that are not there
- colors that are not hexadecimal
- a sheet kept outside `xl/worksheets`, or listed without a relationship
- names of a sheet that is not there; names of a chart sheet, when saving
- a note with an empty run of text
- a workbook with names but no worksheets

Refused:
- no styles part; a workbook part not called `xl/workbook.xml`; part names in another case or
  with backslashes; absolute targets of notes; notes or tables whose part is gone
- rows and cells without a reference
- what-if data tables (cells now keep their saved value)
- `!` in the name of a sheet with formulas
- "Strict Open XML" files
- tables without a `name`; hyperlinks and conditional formats that cannot be read (now skipped)

Read wrongly:
- typed cells without a value, as 0 or as the first shared string
- cells of type `d` (ISO dates), as errors
- `<b val="0"/>` and the like, as on; border style `none`, as thin; `dotted` and the styles with
  capitals, as thin; font sizes with a fraction, as 11; diagonal borders, never
- frozen panes with a fraction in the split or in the state `frozenSplit`; `showGridLines="true"`
- table names in formulas, when `displayName` differs from `name`
- shared strings that cannot be read, as empty text (now an error)

Also: errors name the part they are about, a merged range of the whole sheet no longer hangs,
and nothing is printed to the console for elements the importer does not know.
