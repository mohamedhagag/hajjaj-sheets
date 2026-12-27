//! The sample workbook: a sales table with live totals and an Arabic, right-to-left invoice.

use ironcalc_base::cf_types::CfRuleInput;
use ironcalc_base::types::Color;
use ironcalc_base::BorderArea;

use crate::carry::AutoFilter;
use crate::doc::{area, Doc, Tx, COL_PX, ROW_PX};

fn put(t: &mut Tx, s: u32, r: i32, c: i32, v: &str) {
    t.op(|m| m.set_user_input(s, r, c, v)).unwrap();
}
fn st(t: &mut Tx, s: u32, r: [i32; 4], kv: &[(&str, &str)]) {
    for (k, v) in kv {
        t.style(|m| m.update_range_style(&area(s, r), k, v)).unwrap();
    }
}
fn width(t: &mut Tx, s: u32, c: i32, px: f64) {
    t.style(|m| m.set_columns_width(s, c, c, px / COL_PX)).unwrap();
}
fn height(t: &mut Tx, s: u32, r: i32, px: f64) {
    t.style(|m| m.set_rows_height(s, r, r, px / ROW_PX)).unwrap();
}
fn line(t: &mut Tx, s: u32, r: [i32; 4], kind: &str, color: &str) {
    let b: BorderArea = serde_json::from_value(serde_json::json!({"item": {"style": "thin", "color": color}, "type": kind})).unwrap();
    t.style(|m| m.set_area_with_border(&area(s, r), &b)).unwrap();
}

pub fn build() -> Doc {
    let mut d = Doc::blank();
    d.name = "Sales 2026".into();
    let people = [
        ("Laila Haddad", "Riyadh", 48200, 51900, 60350, 71200, 220000),
        ("Omar Farouk", "Cairo", 39100, 42750, 38900, 47600, 180000),
        ("Sara Nasser", "Dubai", 61400, 58200, 66100, 73900, 240000),
        ("Yusuf Karim", "Amman", 27800, 31200, 29950, 35400, 130000),
        ("Nour Saleh", "Riyadh", 52300, 49800, 57600, 62100, 215000),
        ("Hana Aziz", "Cairo", 33600, 36900, 41200, 39800, 160000),
        ("Karim Mansour", "Dubai", 44900, 47300, 52800, 58700, 200000),
        ("Dana Khalil", "Amman", 30100, 28700, 34600, 38200, 125000),
    ];
    d.tx(|t| {
        t.op(|m| m.rename_sheet(0, "Sales"))?;
        put(t, 0, 1, 1, "Sales by person, 2026");
        put(t, 0, 2, 1, "Quarterly revenue in US dollars");
        for (i, h) in ["Name", "City", "Q1", "Q2", "Q3", "Q4", "Total", "Target", "Reached", "Average"].iter().enumerate() {
            put(t, 0, 4, i as i32 + 1, h);
        }
        for (i, p) in people.iter().enumerate() {
            let r = 5 + i as i32;
            put(t, 0, r, 1, p.0);
            put(t, 0, r, 2, p.1);
            for (j, q) in [p.2, p.3, p.4, p.5].iter().enumerate() {
                put(t, 0, r, 3 + j as i32, &q.to_string());
            }
            put(t, 0, r, 7, &format!("=SUM(C{r}:F{r})"));
            put(t, 0, r, 8, &p.6.to_string());
            put(t, 0, r, 9, &format!("=G{r}/H{r}"));
            put(t, 0, r, 10, &format!("=AVERAGE(C{r}:F{r})"));
        }
        put(t, 0, 13, 1, "Total");
        for (c, l) in [(3, "C"), (4, "D"), (5, "E"), (6, "F"), (7, "G"), (8, "H")] {
            put(t, 0, 13, c, &format!("=SUM({l}5:{l}12)"));
        }
        put(t, 0, 13, 9, "=G13/H13");
        put(t, 0, 15, 1, "Best result");
        put(t, 0, 15, 3, "=INDEX(A5:A12,MATCH(MAX(G5:G12),G5:G12,0))");
        put(t, 0, 16, 1, "Riyadh total");
        put(t, 0, 16, 3, "=SUMIF(B5:B12,\"Riyadh\",G5:G12)");
        put(t, 0, 17, 1, "People above target");
        put(t, 0, 17, 3, "=COUNTIF(I5:I12,\">=1\")");
        st(t, 0, [1, 1, 1, 1], &[("font.size", "20"), ("font.b", "true"), ("font.color", "#0E5A45")]);
        st(t, 0, [2, 1, 2, 1], &[("font.color", "#64726E")]);
        st(t, 0, [4, 1, 4, 10], &[("font.b", "true"), ("font.color", "#FFFFFF"), ("fill.color", "#0E7A5A"), ("alignment.vertical", "center")]);
        st(t, 0, [4, 3, 4, 10], &[("alignment.horizontal", "right")]);
        st(t, 0, [5, 3, 13, 8], &[("num_fmt", "$#,##0")]);
        st(t, 0, [5, 10, 12, 10], &[("num_fmt", "$#,##0")]);
        st(t, 0, [5, 9, 13, 9], &[("num_fmt", "0.0%")]);
        st(t, 0, [13, 1, 13, 10], &[("font.b", "true"), ("fill.color", "#E4F1EC")]);
        st(t, 0, [15, 1, 17, 1], &[("font.color", "#64726E")]);
        st(t, 0, [15, 3, 17, 3], &[("font.b", "true"), ("alignment.horizontal", "left")]);
        st(t, 0, [16, 3, 16, 3], &[("num_fmt", "$#,##0")]);
        line(t, 0, [5, 1, 12, 10], "CenterH", "#E1E6E4");
        line(t, 0, [13, 1, 13, 10], "Top", "#0E7A5A");
        for (c, w) in [(1, 150.0), (2, 96.0), (3, 92.0), (4, 92.0), (5, 92.0), (6, 92.0), (7, 112.0), (8, 112.0), (9, 104.0), (10, 96.0)] {
            width(t, 0, c, w);
        }
        height(t, 0, 1, 36.0);
        height(t, 0, 4, 28.0);
        t.style(|m| m.set_frozen_rows_count(0, 4))?;
        t.style(|m| m.set_show_grid_lines(0, false))?;
        t.op(|m| m.add_conditional_formatting(0, "G5:G12", CfRuleInput::DataBar {
            min: None, max: None,
            positive_color: Color::from_rgb("#63C384").unwrap(),
            negative_color: Color::from_rgb("#FF555A").unwrap(),
            is_gradient: true, show_value: true,
        }))?;
        for (op, i) in [(ironcalc_base::cf_types::ValueOperator::GreaterThanOrEqual, 2), (ironcalc_base::cf_types::ValueOperator::LessThan, 0)] {
            t.op(|m| m.add_conditional_formatting(0, "I5:I12", CfRuleInput::CellIs {
                operator: op, formula: "1".into(), formula2: None, format: crate::dialogs::look(i), stop_if_true: false,
            }))?;
        }

        // Arabic invoice
        t.op(|m| m.new_sheet())?;
        t.op(|m| m.rename_sheet(1, "فاتورة"))?;
        put(t, 1, 1, 1, "فاتورة مبيعات رقم 1042");
        put(t, 1, 2, 1, "شركة حجاج للتجارة (Hajjaj Trading)");
        for (i, h) in ["م", "الصنف", "الكمية", "سعر الوحدة", "الإجمالي"].iter().enumerate() {
            put(t, 1, 4, i as i32 + 1, h);
        }
        for (i, (n, q, p)) in [("مكتب خشبي", 4, 1250.0), ("كرسي مكتب مريح", 8, 640.5), ("شاشة LED مقاس 27 بوصة", 6, 899.0), ("طابعة ليزر", 2, 1480.0), ("حامل ملفات", 12, 75.25)].iter().enumerate() {
            let r = 5 + i as i32;
            put(t, 1, r, 1, &(i + 1).to_string());
            put(t, 1, r, 2, n);
            put(t, 1, r, 3, &q.to_string());
            put(t, 1, r, 4, &p.to_string());
            put(t, 1, r, 5, &format!("=C{r}*D{r}"));
        }
        for (r, l, f) in [(10, "المجموع", "=SUM(E5:E9)"), (11, "ضريبة القيمة المضافة 15%", "=E10*15%"), (12, "المبلغ المستحق", "=E10+E11")] {
            put(t, 1, r, 2, l);
            put(t, 1, r, 5, f);
        }
        put(t, 1, 14, 1, "ملاحظة: يتم السداد خلال 30 يومًا من تاريخ الفاتورة عبر التحويل البنكي (IBAN).");
        t.op(|m| m.merge_cells(&area(1, [1, 1, 1, 5])))?;
        t.op(|m| m.merge_cells(&area(1, [2, 1, 2, 5])))?;
        t.op(|m| m.merge_cells(&area(1, [14, 1, 15, 5])))?;
        st(t, 1, [1, 1, 1, 1], &[("font.size", "18"), ("font.b", "true"), ("font.color", "#0E5A45"), ("alignment.horizontal", "center")]);
        st(t, 1, [2, 1, 2, 1], &[("font.color", "#64726E"), ("alignment.horizontal", "center")]);
        st(t, 1, [4, 1, 4, 5], &[("font.b", "true"), ("font.color", "#FFFFFF"), ("fill.color", "#0E7A5A"), ("alignment.horizontal", "center"), ("alignment.vertical", "center")]);
        st(t, 1, [5, 1, 9, 1], &[("alignment.horizontal", "center")]);
        st(t, 1, [5, 3, 9, 3], &[("alignment.horizontal", "center")]);
        st(t, 1, [5, 4, 12, 5], &[("num_fmt", "#,##0.00 \"ر.س\"")]);
        st(t, 1, [12, 1, 12, 5], &[("font.b", "true"), ("fill.color", "#E4F1EC")]);
        st(t, 1, [14, 1, 14, 1], &[("alignment.wrap_text", "true"), ("alignment.vertical", "top"), ("font.color", "#64726E")]);
        line(t, 1, [4, 1, 12, 5], "All", "#C9D6D1");
        for (c, w) in [(1, 44.0), (2, 220.0), (3, 80.0), (4, 130.0), (5, 140.0)] {
            width(t, 1, c, w);
        }
        height(t, 1, 1, 38.0);
        height(t, 1, 4, 28.0);
        t.m.set_selected_sheet(0)
    })
    .expect("the sample is valid");
    let id = d.ws(0).sheet_id;
    d.filters.insert(id, AutoFilter { range: [4, 1, 12, 10], ..Default::default() });
    let id = d.ws(1).sheet_id;
    d.rtl.insert(id);
    d.settled();
    d
}
