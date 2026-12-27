"""Writes the workbook used by tests/files.rs. Needs openpyxl and Pillow."""
import sys, io, datetime
from openpyxl import Workbook
from openpyxl.chart import BarChart, Reference
from openpyxl.comments import Comment
from openpyxl.drawing.image import Image
from openpyxl.formatting.rule import CellIsRule, ColorScaleRule
from openpyxl.styles import Font, PatternFill, Alignment, Border, Protection, Side
from openpyxl.worksheet.datavalidation import DataValidation
from openpyxl.worksheet.table import Table, TableStyleInfo
from openpyxl.workbook.defined_name import DefinedName
from PIL import Image as P

wb = Workbook()
a = wb.active
a.title = "Data & more"
a.append(["Item", "Qty", "Price", "Total", "When"])
for i in range(1, 11):
    a.append([f"Item {i}", i, i * 1.5, f"=B{i+1}*C{i+1}", datetime.date(2026, 1, i)])
a["G1"] = "=SUM(D2:D11)"
a["G2"] = '=IFERROR(VLOOKUP("Item 3",A2:D11,4,FALSE),"none")'
a["G3"] = "=SUM(prices)"
a["G4"] = '=TEXT(E2,"yyyy-mm-dd")'
wb.defined_names["prices"] = DefinedName("prices", attr_text="'Data & more'!$C$2:$C$11")
for c in a[1]:
    c.font = Font(name="Arial", bold=True, color="FFFFFF", size=14)
    c.fill = PatternFill("solid", fgColor="1F4E79")
    c.border = Border(bottom=Side("medium", color="FF0000"))
for r in range(2, 12):
    a.cell(r, 3).number_format = '#,##0.00 "SAR"'
    a.cell(r, 5).number_format = "dd/mm/yyyy"
a["A13"] = "merged"
a.merge_cells("A13:C14")
a["A13"].alignment = Alignment(horizontal="center", vertical="center", wrap_text=True)
a.column_dimensions["A"].width = 25
a.column_dimensions["F"].font = Font(italic=True)
a["A3"].alignment = Alignment(indent=2, textRotation=0)
a["A4"].alignment = Alignment(horizontal="right", textRotation=45, readingOrder=2)
a["B3"].protection = Protection(locked=False)
a.row_dimensions[1].height = 30
a.freeze_panes = "B2"
a.auto_filter.ref = "A1:E11"
a.conditional_formatting.add("B2:B11", CellIsRule(operator="greaterThan", formula=["5"], fill=PatternFill(bgColor="FFC7CE")))
a.conditional_formatting.add("C2:C11", ColorScaleRule(start_type="min", start_color="FFFFFF", end_type="max", end_color="63BE7B"))
dv = DataValidation(type="list", formula1='"Yes,No"')
dv.add("H1:H5")
a.add_data_validation(dv)
a["B2"].comment = Comment("Check this", "Sam")
a["A2"].hyperlink = "https://example.com/"
ch = BarChart()
ch.add_data(Reference(a, min_col=2, min_row=1, max_row=11), titles_from_data=True)
a.add_chart(ch, "J2")
b = io.BytesIO()
P.new("RGB", (40, 30), (14, 122, 90)).save(b, "PNG")
b.seek(0)
a.add_image(Image(b), "J20")
a.page_setup.orientation = "landscape"
r = wb.create_sheet("عربي")
r.sheet_view.rightToLeft = True
r["A1"] = "مرحبا"
r["A2"] = "='Data & more'!G1"
t = wb.create_sheet("T")
for row in [["k", "v"], ["a", 1], ["b", 2]]:
    t.append(row)
tb = Table(displayName="Tab", ref="A1:B3")
tb.tableStyleInfo = TableStyleInfo(name="TableStyleMedium2", showRowStripes=True)
t.add_table(tb)
t["D1"] = "=SUM(Tab[v])"
h = wb.create_sheet("Hidden")
h.sheet_state = "hidden"
wb.save(sys.argv[1])
