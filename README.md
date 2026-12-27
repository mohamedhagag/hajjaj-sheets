# Hajjaj Sheets

A fast desktop spreadsheet written in Rust. It opens and saves Excel workbooks and works
in both directions, with full right-to-left sheets and Arabic text.

![The sample sales sheet](docs/sales.png)

![A right-to-left Arabic invoice](docs/invoice.png)

## Download

Get the [latest release](https://github.com/mohamedhagag/hajjaj-sheets/releases/latest) for Linux
(AppImage), Windows (installer) or macOS. The release page says which file to pick and how to get past the
first-launch warning.

The app looks for a new version on GitHub every few hours when it starts, checks the download
against the SHA-256 that GitHub publishes, and installs it for the next launch. Nothing about
you or your files is sent. Turn it off with File > Update automatically.

## Opening files from the desktop

Once the app is set up, `.xlsx`, `.xlsm`, `.xls`, `.xlsb`, `.ods`, `.csv` and `.tsv` files offer it
under "Open with". The Windows installer, the macOS app and AppImageLauncher do that by
themselves. **File > Open Excel and CSV files with this app** makes it the default: on Linux it
also adds the app to the menu, and on Windows it opens the settings page where you confirm.

## Run from source

```
cargo run --release                 # new workbook
cargo run --release -- file.xlsx    # open a file
cargo run --release -- --sample     # sample workbook with an Arabic invoice
```

The finished program is `target/release/hajjaj-sheets`. Fonts are built in. The first build
compiles every library, so it takes several minutes.

## What it does

- **Cells**: copy, cut and paste (with values, formats and transpose), fill handle (double-click it to fill
  down beside your data), series,
  row numbering, merge and unmerge, split text to columns, find and replace, links, names.
- **Rows, columns, sheets**: insert, delete, hide, resize, fit to contents (double-click the heading), freeze; add,
  rename, move, duplicate, hide and colour sheets.
- **Formatting**: fonts, colours, borders, alignment, wrapping, number formats, format
  painter, highlight rules, data bars, colour scales and icons.
- **Data**: sort by several columns, filter, remove duplicates.
- **Formulas**: about 500 Excel functions, with completion, argument hints, coloured
  references, point-and-click ranges and F4 to lock a reference.
- **Right to left**: View > Right to left mirrors the sheet and is stored the way Excel
  stores it. Arabic letters join, and numbers and Latin words keep their order inside
  Arabic text.
- Right-click works on cells, row and column headings, and sheet tabs.
- Undo covers everything, one step for each action. File > Keyboard shortcuts lists the keys.

## Excel files

| Format | Open | Save |
| --- | --- | --- |
| `.xlsx` | yes | yes |
| `.xlsm` | yes, without macros | as `.xlsx` |
| `.csv`, `.tsv` | yes | yes (current sheet, values only) |
| `.xls`, `.xlsb`, `.ods` | values and formulas, without formatting | as `.xlsx` |

- **Kept but not shown**: charts, pictures, notes, dropdown (validation) rules, page setup
  and sheet protection are written back when you save.
- Text rotation and shrink-to-fit are also kept but not shown. Cells you reformat lose them.
- **Not kept**: macros, pivot table definitions, table objects, sparklines, slicers and links
  to other workbooks. The app lists what would be lost and asks before it overwrites a file.
- There is no printing or PDF export, and you can't create charts.

## Speed

Measured with 500,000 cells (50,000 rows by 10 columns) on an 8-core Linux desktop. Opening,
saving and sorting depend on the engine and the size of the sheet; drawing does not.

| Action | Time |
| --- | --- |
| Open `.xlsx` / `.csv` | 0.3 s / 0.1 s |
| Save `.xlsx` | 0.3 s |
| Sort 50,000 rows | 0.9 s |
| Fill 20,000 formulas | 0.2 s |
| Edit a cell with 20,000 formulas present | 0.04 s |
| Draw a frame | 5 to 6 ms |

Every edit recalculates the whole workbook, so very formula-heavy files respond more slowly.

## Libraries

[IronCalc](https://www.ironcalc.com) calculates and reads and writes xlsx.
[egui](https://github.com/emilk/egui) draws the interface on the GPU.
[calamine](https://github.com/tafia/calamine) reads the older formats.
Icons are from [Phosphor](https://phosphoricons.com) (MIT). The Carlito, Inter and Noto Sans
Arabic fonts are under the SIL Open Font License; Inter's private-use glyphs were removed
because they clash with the icons. Licence texts are in `assets/fonts`.

## Tests

```
cargo test
python3 tests/verify.py      # checks saved files with openpyxl and LibreOffice
```

`SHOTS=dir cargo test --test ui` also saves screenshots.

## Release a new version

The icons are drawn from `packaging/icon.svg` and `icon-small.svg` by `packaging/icons.sh`.

Change `version` in `Cargo.toml`, run `cargo check` so `Cargo.lock` follows, commit, then push a
matching tag such as `v0.2.0`. GitHub builds and publishes the downloads, and installed copies
update themselves.

## Licence

[MIT](LICENSE). The bundled fonts keep their own licence, the SIL Open Font License; see
`assets/fonts`.
