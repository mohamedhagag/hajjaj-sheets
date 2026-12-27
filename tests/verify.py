"""Checks the files saved by tests/files.rs with openpyxl and LibreOffice.

    cargo test --test files && python3 tests/verify.py

Also makes .xls and .ods files, which the next `cargo test` run opens.
"""
import pathlib, subprocess, sys, tempfile, zipfile
import xml.etree.ElementTree as ET
from openpyxl import load_workbook

root = pathlib.Path(__file__).parent.parent
out = root / "target/files"
bad = 0


def check(name, got, want):
    global bad
    if got != want:
        bad += 1
        print(f"FAIL {name}: got {got!r}, want {want!r}")


for f in ["excel_saved.xlsx", "sample.xlsx"]:
    z = zipfile.ZipFile(out / f)
    names = z.namelist()
    check(f"{f} unique parts", len(names), len(set(names)))
    for n in names:
        if n.endswith((".xml", ".rels", ".vml")):
            ET.fromstring(z.read(n))
    types = ET.fromstring(z.read("[Content_Types].xml"))
    for o in types:
        p = o.get("PartName")
        if p:
            check(f"{f} content type for {p}", p[1:] in names, True)
    for n in names:
        if n.endswith(".rels"):
            base = pathlib.PurePosixPath(n).parent.parent
            for r in ET.fromstring(z.read(n)):
                if r.get("TargetMode") == "External":
                    continue
                t = r.get("Target")
                p = t[1:] if t.startswith("/") else str(base / t)
                parts = []
                for x in p.split("/"):
                    parts.pop() if x == ".." else parts.append(x)
                check(f"{f} {n} -> {t}", "/".join(parts) in names, True)
    # Element order is what Excel is strict about
    order = "sheetPr dimension sheetViews sheetFormatPr cols sheetData sheetCalcPr sheetProtection protectedRanges scenarios autoFilter sortState dataConsolidate customSheetViews mergeCells phoneticPr conditionalFormatting dataValidations hyperlinks printOptions pageMargins pageSetup headerFooter rowBreaks colBreaks customProperties cellWatches ignoredErrors smartTags drawing legacyDrawing legacyDrawingHF picture oleObjects controls webPublishItems tableParts extLst".split()
    for n in names:
        if n.startswith("xl/worksheets/sheet"):
            idx = [order.index(e.tag.split("}")[1]) for e in ET.fromstring(z.read(n))]
            check(f"{f} {n} element order", idx, sorted(idx))

a = load_workbook(root / "tests/fixtures/excel.xlsx")
b = load_workbook(out / "excel_saved.xlsx")
check("sheets", b.sheetnames, a.sheetnames)
for x, y in zip(a, b):
    n = x.title
    check(n + " state", y.sheet_state, x.sheet_state)
    check(n + " rtl", bool(y.sheet_view.rightToLeft), bool(x.sheet_view.rightToLeft))
    check(n + " freeze", y.freeze_panes, x.freeze_panes)
    check(n + " merges", sorted(map(str, y.merged_cells.ranges)), sorted(map(str, x.merged_cells.ranges)))
    check(n + " filter", y.auto_filter.ref, x.auto_filter.ref)
    check(n + " validations", len(y.data_validations.dataValidation), len(x.data_validations.dataValidation))
    check(n + " rules", sum(len(c.rules) for c in y.conditional_formatting), sum(len(c.rules) for c in x.conditional_formatting))
    check(n + " charts", len(y._charts), len(x._charts))
    check(n + " images", len(y._images), len(x._images))
    check(n + " orientation", y.page_setup.orientation, x.page_setup.orientation)
    for k, d in x.column_dimensions.items():
        if d.width != 13:
            check(f"{n} width {k}", round(y.column_dimensions[k].width, 1), round(d.width, 1))
    for k, d in x.row_dimensions.items():
        if d.height:
            check(f"{n} height {k}", round(y.row_dimensions[k].height or 0, 1), d.height)
    for row in x.iter_rows():
        for c in row:
            e = y[c.coordinate]
            w = f"{n}!{c.coordinate}"
            if type(c).__name__ == "MergedCell":
                continue
            # Table objects aren't kept, so formulas that name one become plain ranges
            want = {"=SUM(Tab[v])": "=SUM($B$2:$B$3)"}.get(c.value, c.value)
            check(w, str(e.value), str(want))
            check(w + " format", e.number_format, c.number_format)
            check(w + " font", (e.font.name, e.font.sz, bool(e.font.b), bool(e.font.i)), (c.font.name, c.font.sz, bool(c.font.b), bool(c.font.i)))
            if c.fill.fill_type:
                check(w + " fill", e.fill.fgColor.rgb[-6:], c.fill.fgColor.rgb[-6:])
            check(w + " border", e.border.bottom.style, c.border.bottom.style)
            check(w + " align", *[(x.alignment.horizontal, bool(x.alignment.wrap_text), x.alignment.indent, x.alignment.textRotation, x.alignment.readingOrder) for x in (e, c)])
            check(w + " locked", e.protection.locked, c.protection.locked)
            check(w + " comment", e.comment and e.comment.text, c.comment and c.comment.text)
            check(w + " link", e.hyperlink and e.hyperlink.target, c.hyperlink and c.hyperlink.target)
check("default column width", b.worksheets[0].column_dimensions["F"].width in (13, 8.43, 9.140625), True)
print("column F", b.worksheets[0].column_dimensions["F"].width)

with tempfile.TemporaryDirectory() as t:
    def lo(fmt, src, to):
        subprocess.run(["soffice", f"-env:UserInstallation=file://{t}/p", "--headless", "--convert-to", fmt, "--outdir", to, src], check=True, capture_output=True, timeout=90)

    # LibreOffice recalculates and must agree with the values we saved
    lo("xlsx", out / "excel_saved.xlsx", t)
    v = load_workbook(f"{t}/excel_saved.xlsx", data_only=True)
    ours = load_workbook(out / "excel_saved.xlsx", data_only=True)
    for s in ours.sheetnames:
        for row in ours[s].iter_rows():
            for c in row:
                g, w = v[s][c.coordinate].value, c.value
                if isinstance(w, float):
                    g, w = round(g, 6), round(w, 6)
                check(f"LibreOffice {s}!{c.coordinate}", g, w)
    lo("pdf", out / "sample.xlsx", str(out))
    for f in ["xls", "ods"]:
        lo(f, root / "tests/fixtures/excel.xlsx", t)
        (out / f"legacy.{f}").write_bytes(pathlib.Path(f"{t}/excel.{f}").read_bytes())

print("all good" if not bad else f"{bad} problems")
sys.exit(bool(bad))
