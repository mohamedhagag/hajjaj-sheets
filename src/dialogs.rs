//! Modal dialogs, the find panel and the filter popup.

use std::collections::BTreeSet;
use std::path::PathBuf;

use eframe::egui::{self, vec2, Align, Align2, Button, Color32, Context, Frame, Key, Layout, Margin, Pos2, RichText, TextEdit, Ui};
use egui_phosphor::regular as ph;
use ironcalc_base::cf_types::{CfRule, CfRuleInput, Cfvo, ColorScaleThreshold, Icon, IconThreshold, TextOperator, ValueOperator};
use ironcalc_base::types::{Color, Dxf, DxfFont, Fill, Link};

use crate::app::{absolute, quote, After, App, Cmd};
use crate::carry::col_name;
use crate::doc::{Doc, Res, Series};
use crate::edit::HELP;
use crate::grid::FilterPopup;
use crate::refs::range_name;
use crate::ribbon::{item, sub, FORMATS};
use crate::theme::semibold;

#[derive(Clone, Debug)]
pub enum Dialog {
    Unsaved(After),
    Loss(PathBuf),
    Size { rows: bool, value: String },
    Format { code: Option<String> },
    Series { kind: Series, step: String, stop: String },
    Split { sep: String, custom: String, repeats: bool },
    Link { target: Option<String>, label: String },
    Names { name: String, refers: Option<String> },
    Functions { search: String, pick: String },
    Sort { keys: Vec<(i32, bool)>, header: Option<bool>, range: Option<[i32; 4]> },
    Highlight { rule: usize, a: String, b: String, style: usize },
    Shortcuts,
}

impl Dialog {
    pub fn format() -> Self {
        Dialog::Format { code: None }
    }
    pub fn series() -> Self {
        Dialog::Series { kind: Series::Linear, step: "1".into(), stop: String::new() }
    }
    pub fn split() -> Self {
        Dialog::Split { sep: ",".into(), custom: String::new(), repeats: true }
    }
    pub fn link() -> Self {
        Dialog::Link { target: None, label: String::new() }
    }
    pub fn names() -> Self {
        Dialog::Names { name: String::new(), refers: None }
    }
    pub fn functions() -> Self {
        Dialog::Functions { search: String::new(), pick: "SUM".into() }
    }
    pub fn sort() -> Self {
        Dialog::Sort { keys: vec![], header: None, range: None }
    }
}

const RULES: &[(&str, &str)] = &[
    ("Greater than", ph::CARET_RIGHT),
    ("Less than", ph::CARET_LEFT),
    ("Between", ph::ARROWS_IN_LINE_HORIZONTAL),
    ("Equal to", ph::EQUALS),
    ("Text contains", ph::TEXT_AA),
    ("Duplicate values", ph::COPY_SIMPLE),
    ("Top items", ph::SORT_DESCENDING),
    ("Bottom items", ph::SORT_ASCENDING),
    ("Above average", ph::TREND_UP),
    ("Below average", ph::TREND_DOWN),
    ("Formula is true", ph::FUNCTION),
];

const LOOKS: &[(&str, &str, &str)] = &[
    ("Red", "#FFC7CE", "#9C0006"),
    ("Yellow", "#FFEB9C", "#7F6000"),
    ("Green", "#C6EFCE", "#006100"),
    ("Blue", "#D6E6F8", "#1F4E79"),
];

pub fn cf_menu(app: &mut App, ui: &mut Ui) {
    let s = app.doc.sheet();
    for (i, (t, icon)) in RULES.iter().enumerate() {
        if item(ui, icon, &format!("{t}…"), "") {
            let top = matches!(i, 6 | 7);
            app.cmds.push(Cmd::Dlg(Dialog::Highlight { rule: i, a: if top { "10".into() } else { String::new() }, b: String::new(), style: 0 }));
        }
    }
    ui.separator();
    let mut rule = None;
    sub(ui, ph::CHART_BAR_HORIZONTAL, "Data bars", |ui| {
        for (n, c) in [("Green", "#63C384"), ("Blue", "#638EC6"), ("Orange", "#FFB628"), ("Red", "#FF555A"), ("Purple", "#D6007B")] {
            if item(ui, ph::CHART_BAR_HORIZONTAL, n, "") {
                rule = Some(CfRuleInput::DataBar { min: None, max: None, positive_color: rgb(c), negative_color: rgb("#FF0000"), is_gradient: true, show_value: true });
                ui.close();
            }
        }
    });
    sub(ui, ph::GRADIENT, "Colour scales", |ui| {
        for (n, c) in [
            ("Green to yellow to red", &["#F8696B", "#FFEB84", "#63BE7B"][..]),
            ("Red to yellow to green", &["#63BE7B", "#FFEB84", "#F8696B"][..]),
            ("White to green", &["#FFFFFF", "#63BE7B"][..]),
            ("White to red", &["#FFFFFF", "#F8696B"][..]),
        ] {
            if item(ui, ph::GRADIENT, n, "") {
                let cf = if c.len() == 3 { vec![Cfvo::Min, Cfvo::Percentile(50.0), Cfvo::Max] } else { vec![Cfvo::Min, Cfvo::Max] };
                rule = Some(CfRuleInput::ColorScale { thresholds: cf.into_iter().zip(c).map(|(cfvo, c)| ColorScaleThreshold { cfvo, color: rgb(c) }).collect() });
                ui.close();
            }
        }
    });
    sub(ui, ph::TRAFFIC_SIGNAL, "Icons", |ui| {
        for (n, icon, set) in [
            ("Arrows", ph::ARROW_UP, [Icon::ArrowDown, Icon::ArrowRight, Icon::ArrowUp]),
            ("Traffic lights", ph::CIRCLE, [Icon::Circle, Icon::Circle, Icon::Circle]),
            ("Check marks", ph::CHECK, [Icon::Cross, Icon::Exclamation, Icon::Check]),
        ] {
            if item(ui, icon, n, "") {
                let t = set.into_iter().zip(["#D65532", "#EAC282", "#68A490"]).zip([0.0, 33.0, 67.0]);
                rule = Some(CfRuleInput::IconSet {
                    thresholds: t.map(|((icon, c), p)| IconThreshold { icon, cfvo: Cfvo::Percent(p), color: rgb(c), is_strict: false }).collect(),
                    show_value: true,
                });
                ui.close();
            }
        }
    });
    if let Some(r) = rule {
        let r = add_rule(app, r);
        app.check(r);
    }
    ui.separator();
    let list = app.doc.m.get_conditional_formatting_list(s).unwrap_or_default();
    ui.add_enabled_ui(!list.is_empty(), |ui| {
        sub(ui, ph::ERASER, "Remove rules", |ui| {
            for v in list.iter() {
                if item(ui, ph::X, &format!("{} on {}", rule_name(&v.cf_rule), v.range), "") {
                    let r = app.doc.tx(|t| t.style(|m| m.delete_conditional_formatting(s, v.index as u32)));
                    app.check(r);
                    ui.close();
                }
            }
            ui.separator();
            if item(ui, ph::TRASH, "All rules on this sheet", "") {
                let n = list.len() as u32;
                let r = app.doc.tx(|t| {
                    for i in (0..n).rev() {
                        t.style(|m| m.delete_conditional_formatting(s, i))?;
                    }
                    Ok(())
                });
                app.check(r);
                ui.close();
            }
        });
    });
}

fn rule_name(r: &CfRule) -> &'static str {
    match r {
        CfRule::ColorScale { .. } => "Colour scale",
        CfRule::DataBar { .. } => "Data bar",
        CfRule::IconSet { .. } | CfRule::IconRating { .. } => "Icons",
        CfRule::Text { .. } => "Text",
        CfRule::Formula { .. } => "Formula",
        CfRule::DuplicateValues { .. } => "Duplicates",
        CfRule::Top10 { .. } => "Top items",
        CfRule::Bottom10 { .. } => "Bottom items",
        CfRule::CellIs { .. } => "Value",
        _ => "Rule",
    }
}

fn rgb(s: &str) -> Color {
    Color::from_rgb(s).unwrap_or_default()
}

pub fn look(i: usize) -> Dxf {
    let (_, bg, fg) = LOOKS[i];
    Dxf {
        font: Some(DxfFont { strike: None, u: None, b: None, i: None, sz: None, color: rgb(fg) }),
        fill: Some(Fill { color: rgb(bg) }),
        border: None,
        num_fmt: None,
        alignment: None,
    }
}

fn add_rule(app: &mut App, rule: CfRuleInput) -> Res {
    let s = app.doc.sheet();
    let r = range_name(app.doc.clamp_if_full(s, app.sel()));
    app.doc.tx(|t| t.op(|m| m.add_conditional_formatting(s, &r, rule)))
}

fn heading(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(t).size(17.0).family(semibold()));
    ui.add_space(6.0);
}

enum Act {
    Keep,
    Close,
    Do(Vec<Cmd>),
}

/// Right-aligned buttons: main action, then cancel. Enter triggers the main one.
fn buttons(ui: &mut Ui, main: &str, ok: bool) -> Option<bool> {
    ui.add_space(12.0);
    let mut out = None;
    row_end(ui, |ui| {
        if primary(ui, main, ok) || ok && ui.input(|i| i.key_pressed(Key::Enter)) {
            out = Some(true);
        }
        if ui.button("Cancel").clicked() {
            out = Some(false);
        }
    });
    out
}

/// A row laid out from the right edge, no taller than a button.
fn row_end(ui: &mut Ui, f: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 28.0), Layout::right_to_left(Align::Center), f);
}

fn primary(ui: &mut Ui, t: &str, ok: bool) -> bool {
    let v = ui.visuals();
    let (bg, fg) = (v.hyperlink_color, v.window_fill);
    ui.add_enabled(ok, Button::new(RichText::new(t).family(semibold()).color(fg)).fill(bg)).clicked()
}

fn field(ui: &mut Ui, label: &str, v: &mut String, w: f32, first: bool) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(96.0, 26.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(96.0);
            ui.label(label)
        });
        let mut lay = bidi_layouter;
        let r = ui.add(TextEdit::singleline(v).desired_width(w).layouter(&mut lay));
        if first && ui.memory(|m| m.focused().is_none()) {
            r.request_focus();
        }
    });
}

fn bidi_layouter(ui: &Ui, t: &dyn egui::TextBuffer, _: f32) -> std::sync::Arc<egui::Galley> {
    let f = egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: ui.visuals().text_color(), ..Default::default() };
    if crate::bidi::has_rtl(t.as_str()) {
        return crate::bidi::edit_galley(ui, t.as_str(), &[], &f);
    }
    ui.fonts_mut(|x| x.layout_no_wrap(t.as_str().into(), f.font_id, f.color))
}

pub fn show(app: &mut App, ctx: &Context) {
    find_panel(app, ctx);
    let Some(mut d) = app.dialog.take() else { return };
    let r = egui::Modal::new(egui::Id::new("dialog").with(std::mem::discriminant(&d))).frame(Frame::popup(&ctx.global_style()).inner_margin(20.0).corner_radius(12.0)).show(ctx, |ui| {
        ui.set_width(match d {
            Dialog::Functions { .. } => 560.0,
            Dialog::Names { .. } | Dialog::Shortcuts => 500.0,
            _ => 390.0,
        });
        body(app, ui, &mut d)
    });
    let close = r.should_close();
    match r.inner {
        Act::Do(c) => app.cmds.extend(c),
        Act::Close => app.after_save = None,
        Act::Keep if close => app.after_save = None,
        // A command run from inside may have opened another dialog.
        Act::Keep if app.dialog.is_none() => app.dialog = Some(d),
        Act::Keep => {}
    }
}

fn body(app: &mut App, ui: &mut Ui, d: &mut Dialog) -> Act {
    let s = app.doc.sheet();
    let sel = app.sel();
    let (ar, ac) = app.view().active;
    match d {
        Dialog::Unsaved(after) => {
            heading(ui, "Save your changes?");
            ui.label(format!("“{}” has changes that aren't saved.", crate::bidi::visual(&app.doc.name)));
            ui.add_space(14.0);
            let mut act = Act::Keep;
            row_end(ui, |ui| {
                if primary(ui, "Save", true) {
                    app.after_save = Some(after.clone());
                    act = Act::Do(vec![Cmd::Save]);
                }
                if ui.button("Don't save").clicked() {
                    act = Act::Do(vec![Cmd::Proceed(after.clone())]);
                }
                if ui.button("Cancel").clicked() {
                    act = Act::Close;
                }
            });
            act
        }
        Dialog::Loss(path) => {
            heading(ui, "Some content can't be saved");
            ui.label("Overwriting this file would remove these parts, which this app can't write back:");
            ui.add_space(4.0);
            for l in &app.doc.carry.lost {
                ui.label(format!("•  {l}"));
            }
            ui.add_space(4.0);
            ui.label("Save a copy to keep the original as it is.");
            ui.add_space(14.0);
            let mut act = Act::Keep;
            row_end(ui, |ui| {
                if primary(ui, "Save a copy…", true) {
                    act = Act::Do(vec![Cmd::SaveAs]);
                }
                if ui.button("Overwrite").clicked() {
                    app.doc.loss_accepted = true;
                    act = Act::Do(vec![Cmd::SaveTo(path.clone())]);
                }
                if ui.button("Cancel").clicked() {
                    act = Act::Close;
                }
            });
            act
        }
        Dialog::Size { rows, value } => {
            heading(ui, if *rows { "Row height" } else { "Column width" });
            field(ui, if *rows { "Points" } else { "Characters" }, value, 120.0, true);
            let max = if *rows { 409.0 } else { 255.0 };
            let n = value.trim().parse::<f64>().ok().filter(|n| (0.0..=max).contains(n));
            if n.is_none() {
                ui.label(RichText::new(format!("Enter a number from 0 to {max}")).color(app.pal().danger));
            }
            match buttons(ui, "Apply", n.is_some()) {
                Some(true) => Act::Do(vec![if *rows { Cmd::RowHeight(n.unwrap()) } else { Cmd::ColWidth(n.unwrap()) }]),
                Some(false) => Act::Close,
                None => Act::Keep,
            }
        }
        Dialog::Format { code } => {
            heading(ui, "Number format");
            let code = code.get_or_insert_with(|| app.doc.style_of(s, ar, ac).num_fmt);
            field(ui, "Format code", code, 250.0, true);
            let v = match app.doc.value(s, ar, ac) {
                ironcalc_base::cell::CellValue::Number(n) => n,
                _ => 1234.5,
            };
            let f = crate::doc::show_number(v, code);
            ui.horizontal(|ui| {
                ui.allocate_ui(vec2(96.0, 22.0), |ui| {
                    ui.set_min_width(96.0);
                    ui.label("Preview")
                });
                match f.error {
                    None => ui.label(RichText::new(crate::bidi::visual(&f.text)).family(semibold())),
                    Some(_) => ui.label(RichText::new("This code isn't valid").color(app.pal().danger)),
                }
            });
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height(230.0).show(ui, |ui| {
                let more = [
                    ("Red negatives", "#,##0.00;[Red]-#,##0.00", "-1,234.50"),
                    ("Thousands (K)", "#,##0.0,\"K\"", "1.2K"),
                    ("Day and month", "d mmm", "31 Dec"),
                    ("Weekday", "dddd", "Thursday"),
                    ("Date and time", "yyyy-mm-dd hh:mm", "2026-12-31 13:30"),
                    ("Duration", "[h]:mm", "29:30"),
                    ("Leading zeros", "00000", "01234"),
                ];
                for (n, c, ex) in FORMATS.iter().chain(&more) {
                    if item(ui, if c == code { ph::CHECK } else { " " }, n, &crate::bidi::visual(ex)) {
                        *code = c.to_string();
                    }
                }
            });
            match buttons(ui, "Apply", f.error.is_none() && !code.is_empty()) {
                Some(true) => Act::Do(vec![Cmd::Style("num_fmt", code.clone())]),
                Some(false) => Act::Close,
                None => Act::Keep,
            }
        }
        Dialog::Series { kind, step, stop } => {
            heading(ui, "Fill a series");
            ui.label("Starts from the first selected cell and fills the selection.");
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for (k, t) in [(Series::Linear, "Add"), (Series::Growth, "Multiply"), (Series::Weekday, "Weekdays"), (Series::Month, "Months"), (Series::Year, "Years")] {
                    ui.selectable_value(kind, k, t);
                }
            });
            field(ui, "Step", step, 100.0, true);
            field(ui, "Stop at", stop, 100.0, false);
            let n = step.trim().parse::<f64>().ok();
            let end = if stop.trim().is_empty() { Some(None) } else { stop.trim().parse::<f64>().ok().map(Some) };
            let many = sel[0] != sel[2] || sel[1] != sel[3];
            if !many {
                ui.label(RichText::new("Select the cells to fill first").color(app.pal().danger));
            }
            match buttons(ui, "Fill", n.is_some() && end.is_some() && many) {
                Some(true) => {
                    let r = app.doc.series(s, sel, *kind, n.unwrap(), end.unwrap());
                    app.check(r);
                    Act::Do(vec![])
                }
                Some(false) => Act::Close,
                None => Act::Keep,
            }
        }
        Dialog::Split { sep, custom, repeats } => {
            heading(ui, "Split text to columns");
            ui.label("Separate at");
            ui.horizontal_wrapped(|ui| {
                for (v, t) in [(",", "Comma"), (";", "Semicolon"), (" ", "Space"), ("\t", "Tab"), ("-", "Dash"), ("،", "Arabic comma"), ("", "Other")] {
                    ui.selectable_value(sep, v.to_string(), t);
                }
            });
            if sep.is_empty() {
                field(ui, "Separator", custom, 100.0, true);
            }
            ui.checkbox(repeats, "Treat repeated separators as one");
            let real = if sep.is_empty() { custom.clone() } else { sep.clone() };
            let sample = app.doc.text(s, sel[0], sel[1]);
            if !real.is_empty() && !sample.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for p in sample.split(&real).map(str::trim).filter(|p| !*repeats || !p.is_empty()).take(8) {
                        Frame::new().fill(app.pal().hover).corner_radius(5.0).inner_margin(Margin::symmetric(8, 4)).show(ui, |ui| ui.label(crate::bidi::visual(p)));
                    }
                });
            }
            match buttons(ui, "Split", !real.is_empty()) {
                Some(true) => {
                    let r = app.doc.split_text(s, sel, &real, *repeats);
                    app.check(r);
                    Act::Do(vec![])
                }
                Some(false) => Act::Close,
                None => Act::Keep,
            }
        }
        Dialog::Link { target, label } => {
            heading(ui, "Link");
            let t = target.get_or_insert_with(|| {
                *label = app.doc.text(s, ar, ac);
                match app.doc.m.get_cell_link(s, ar, ac) {
                    Ok(Some(Link::External { target, .. })) => target,
                    Ok(Some(Link::Internal { location, .. })) => location,
                    _ => String::new(),
                }
            });
            field(ui, "Address", t, 250.0, true);
            field(ui, "Text", label, 250.0, false);
            ui.label(RichText::new("A web address, an email address, or a cell such as Sheet2!A1").size(11.5).color(app.pal().weak));
            match buttons(ui, "Save link", !t.trim().is_empty()) {
                Some(true) => {
                    let t = t.trim().to_string();
                    let f = format!("={}", t.trim_start_matches('#'));
                    let cell = crate::refs::tokens(&f).first().is_some_and(|x| matches!(x, crate::refs::Tok::Ref { full, .. } if *full == (1..f.len())));
                    let link = if cell {
                        Link::Internal { location: t.trim_start_matches('#').into(), tooltip: None }
                    } else {
                        let t = if t.contains("://") || t.starts_with("mailto:") { t.clone() } else if t.contains('@') { format!("mailto:{t}") } else { format!("https://{t}") };
                        Link::External { target: t, tooltip: None }
                    };
                    let l = if label.is_empty() { t } else { label.clone() };
                    let l = (l != app.doc.text(s, ar, ac)).then_some(l);
                    let r = app.doc.tx(|x| x.op(|m| m.set_cell_link(s, ar, ac, link, l.as_deref())));
                    app.check(r);
                    Act::Do(vec![])
                }
                Some(false) => Act::Close,
                None => Act::Keep,
            }
        }
        Dialog::Names { name, refers } => {
            heading(ui, "Names");
            let refers = refers.get_or_insert_with(|| format!("{}!{}", quote(&app.doc.ws(s).name), absolute(sel)));
            let list: Vec<_> = app.doc.m.get_defined_name_list().into_iter().filter(|n| !n.0.starts_with("_xlnm")).collect();
            let mut act = Act::Keep;
            if list.is_empty() {
                ui.label(RichText::new("Name a cell or range to use it in formulas, like =SUM(sales).").color(app.pal().weak));
            }
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                for (n, scope, f) in &list {
                    ui.horizontal(|ui| {
                        if ui.add(Button::new(RichText::new(n).family(semibold())).frame_when_inactive(false)).on_hover_text("Go there").clicked() {
                            act = Act::Do(vec![Cmd::Goto(n.clone())]);
                        }
                        ui.label(RichText::new(f).color(app.pal().weak));
                        row_end(ui, |ui| {
                            if ui.add(Button::new(ph::TRASH).frame_when_inactive(false)).on_hover_text("Delete name").clicked() {
                                let r = app.doc.tx(|t| t.op(|m| m.delete_defined_name(n, *scope)));
                                app.check(r);
                            }
                        });
                    });
                }
            });
            ui.separator();
            field(ui, "New name", name, 200.0, true);
            field(ui, "Refers to", refers, 340.0, false);
            match buttons(ui, "Add name", !name.trim().is_empty() && !refers.trim().is_empty()) {
                Some(true) => {
                    let (n, f) = (name.trim().to_string(), refers.trim().trim_start_matches('=').to_string());
                    let r = app.doc.tx(|t| t.op(|m| m.new_defined_name(&n, None, &f)));
                    if r.is_ok() {
                        name.clear();
                    }
                    app.check(r);
                    Act::Keep
                }
                Some(false) => Act::Close,
                None => act,
            }
        }
        Dialog::Functions { search, pick } => {
            heading(ui, "Insert a function");
            let r = ui.add(TextEdit::singleline(search).hint_text("Search by name or purpose, e.g. average").desired_width(f32::INFINITY));
            if ui.memory(|m| m.focused().is_none()) {
                r.request_focus();
            }
            let q = search.trim().to_lowercase();
            let mut list: Vec<&String> = app.functions.iter().filter(|f| {
                q.is_empty() || f.to_lowercase().contains(&q) || crate::edit::help(f).is_some_and(|h| h.2.to_lowercase().contains(&q))
            }).collect();
            list.sort_by_key(|f| (!f.to_lowercase().starts_with(&q), !HELP.iter().any(|h| h.0 == f.as_str())));
            if r.changed() {
                if let Some(f) = list.first() {
                    *pick = f.to_string();
                }
            }
            let mut double = false;
            let mut choose = None;
            egui::ScrollArea::vertical().max_height(290.0).show_rows(ui, 24.0, list.len(), |ui, range| {
                ui.set_min_width(ui.available_width());
                for f in &list[range] {
                    let h = crate::edit::help(f).map_or("", |h| h.2);
                    let mut job = egui::text::LayoutJob::default();
                    let text = ui.visuals().text_color();
                    job.append(&format!("{f}   "), 0.0, egui::TextFormat { font_id: egui::FontId::new(13.0, semibold()), color: text, ..Default::default() });
                    job.append(h, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(12.0), color: ui.visuals().weak_text_color(), ..Default::default() });
                    let r = ui.add(Button::selectable(*f == pick, job).min_size(vec2(ui.available_width(), 23.0)));
                    if r.clicked() {
                        choose = Some(f.to_string());
                    }
                    double |= r.double_clicked();
                }
            });
            if let Some(c) = choose {
                *pick = c;
            }
            ui.add_space(6.0);
            let args = crate::edit::help(pick).map_or("…", |h| h.1);
            ui.label(RichText::new(format!("{pick}({args})")).color(app.pal().accent));
            let ok = app.functions.contains(pick);
            match buttons(ui, "Insert", ok) {
                Some(true) => Act::Do(vec![Cmd::InsertFn(pick.clone())]),
                Some(false) => Act::Close,
                None if double => Act::Do(vec![Cmd::InsertFn(pick.clone())]),
                None => Act::Keep,
            }
        }
        Dialog::Sort { keys, header, range } => {
            heading(ui, "Sort");
            let r = *range.get_or_insert_with(|| app.data_range());
            let head = header.get_or_insert_with(|| app.has_header(r));
            if keys.is_empty() {
                keys.push((ac.clamp(r[1], r[3]), true));
            }
            ui.label(RichText::new(format!("Range {}", range_name(r))).color(app.pal().weak));
            ui.checkbox(head, "The first row has headings");
            let label = |c: i32, h: bool| {
                let t = app.doc.text(s, r[0], c);
                if h && !t.is_empty() { crate::bidi::visual(&t) } else { format!("Column {}", col_name(c)) }
            };
            let mut gone = None;
            let n = keys.len();
            for (i, (c, asc)) in keys.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.allocate_ui(vec2(52.0, 24.0), |ui| {
                        ui.set_min_width(52.0);
                        ui.label(if i == 0 { "Sort by" } else { "Then by" })
                    });
                    egui::ComboBox::from_id_salt(("key", i)).width(140.0).selected_text(label(*c, *head)).show_ui(ui, |ui| {
                        for k in r[1]..=r[3].min(r[1] + 200) {
                            ui.selectable_value(c, k, label(k, *head));
                        }
                    });
                    if ui.button(if *asc { format!("{}  A to Z", ph::SORT_ASCENDING) } else { format!("{}  Z to A", ph::SORT_DESCENDING) }).clicked() {
                        *asc = !*asc;
                    }
                    if n > 1 && ui.add(Button::new(ph::X).frame_when_inactive(false)).clicked() {
                        gone = Some(i);
                    }
                });
            }
            if let Some(i) = gone {
                keys.remove(i);
            }
            if keys.len() < 8 && ui.add(Button::new(format!("{}  Add a level", ph::PLUS)).frame_when_inactive(false)).clicked() {
                let next = (r[1]..=r[3]).find(|c| !keys.iter().any(|k| k.0 == *c)).unwrap_or(r[1]);
                keys.push((next, true));
            }
            let rows = [r[0] + *head as i32, r[1], r[2], r[3]];
            match buttons(ui, "Sort", rows[2] > rows[0]) {
                Some(true) => {
                    let r = app.doc.sort(s, rows, keys);
                    app.check(r);
                    Act::Do(vec![])
                }
                Some(false) => Act::Close,
                None => Act::Keep,
            }
        }
        Dialog::Highlight { rule, a, b, style } => {
            heading(ui, &format!("Highlight cells: {}", RULES[*rule].0.to_lowercase()));
            ui.label(RichText::new(format!("Applies to {}", range_name(app.doc.clamp_if_full(s, sel)))).color(app.pal().weak));
            let need = match *rule {
                0..=4 | 6 | 7 | 10 => 1 + (*rule == 2) as usize,
                _ => 0,
            };
            if need > 0 {
                field(ui, match *rule { 4 => "Text", 6 | 7 => "How many", 10 => "Formula", _ => "Value" }, a, 200.0, true);
            }
            if need > 1 {
                field(ui, "and", b, 200.0, false);
            }
            ui.horizontal(|ui| {
                ui.allocate_ui(vec2(96.0, 26.0), |ui| {
                    ui.set_min_width(96.0);
                    ui.label("Colour")
                });
                for (i, (n, bg, fg)) in LOOKS.iter().enumerate() {
                    let c = |h: &str| crate::grid::hex(h).unwrap_or(Color32::WHITE);
                    let stroke = if *style == i { egui::Stroke::new(2.0, app.pal().accent) } else { egui::Stroke::NONE };
                    if ui.add(Button::new(RichText::new(*n).color(c(fg))).fill(c(bg)).stroke(stroke)).clicked() {
                        *style = i;
                    }
                }
            });
            let ok = (need < 1 || !a.trim().is_empty()) && (need < 2 || !b.trim().is_empty()) && (!matches!(*rule, 6 | 7) || a.trim().parse::<u32>().is_ok_and(|n| n > 0));
            match buttons(ui, "Apply", ok) {
                Some(true) => {
                    // Words need quotes to be a formula; numbers and references don't.
                    let val = |v: &str| {
                        let v = v.trim();
                        let plain = v.parse::<f64>().is_ok() || v.starts_with('"') || !crate::refs::tokens(&format!("={v}")).iter().all(|t| matches!(t, crate::refs::Tok::Other(_)));
                        if let Some(f) = v.strip_prefix('=') { f.to_string() } else if plain { v.to_string() } else { format!("\"{v}\"") }
                    };
                    let format = look(*style);
                    let is = |operator, formula2| CfRuleInput::CellIs { operator, formula: val(a), formula2, format: look(*style), stop_if_true: false };
                    let n = a.trim().parse().unwrap_or(10);
                    let rule = match *rule {
                        0 => is(ValueOperator::GreaterThan, None),
                        1 => is(ValueOperator::LessThan, None),
                        2 => is(ValueOperator::Between, Some(val(b))),
                        3 => is(ValueOperator::Equal, None),
                        4 => CfRuleInput::Text { operator: TextOperator::Contains, value: a.clone(), format, stop_if_true: false },
                        5 => CfRuleInput::DuplicateValues { format, stop_if_true: false },
                        6 => CfRuleInput::Top10 { rank: n, percent: false, format, stop_if_true: false },
                        7 => CfRuleInput::Bottom10 { rank: n, percent: false, format, stop_if_true: false },
                        8 => CfRuleInput::AboveAverage { format, stop_if_true: false },
                        9 => CfRuleInput::BelowAverage { format, stop_if_true: false },
                        _ => CfRuleInput::Formula { formula: a.trim().trim_start_matches('=').into(), format, stop_if_true: false },
                    };
                    let r = add_rule(app, rule);
                    app.check(r);
                    Act::Do(vec![])
                }
                Some(false) => Act::Close,
                None => Act::Keep,
            }
        }
        Dialog::Shortcuts => {
            heading(ui, "Keyboard shortcuts");
            egui::Grid::new("keys").num_columns(4).spacing(vec2(18.0, 5.0)).show(ui, |ui| {
                let keys = [
                    ("Edit cell", "F2"), ("Cancel", "Esc"),
                    ("New line in cell", "Alt+Enter"), ("Fill selection with entry", "Ctrl+Enter"),
                    ("Undo / redo", "Ctrl+Z / Y"), ("Cut / copy / paste", "Ctrl+X / C / V"),
                    ("Paste values", "Ctrl+Shift+V"), ("Fill down / right", "Ctrl+D / R"),
                    ("Jump to edge of data", "Ctrl+Arrow"), ("Select to edge", "Ctrl+Shift+Arrow"),
                    ("Select column / row", "Ctrl / Shift+Space"), ("Select all", "Ctrl+A"),
                    ("Sum", "Alt+="), ("Lock a reference ($)", "F4"),
                    ("Insert / delete", "Ctrl + / −"), ("Hide row / column", "Ctrl+9 / 0"),
                    ("Format cells", "Ctrl+1"), ("Filter", "Ctrl+Shift+L"),
                    ("Find / replace", "Ctrl+F / H"), ("Link", "Ctrl+K"),
                    ("Previous / next sheet", "Ctrl+PgUp / PgDn"), ("Today's date", "Ctrl+;"),
                ];
                for p in keys.chunks(2) {
                    for (t, k) in p {
                        ui.label(*t);
                        ui.label(RichText::new(*k).family(semibold()).color(app.pal().accent));
                    }
                    ui.end_row();
                }
            });
            ui.add_space(12.0);
            let mut act = Act::Keep;
            row_end(ui, |ui| {
                if primary(ui, "Done", true) {
                    act = Act::Close;
                }
            });
            act
        }
    }
}

// -------------------------------------------------------------------- find

#[derive(Default)]
pub struct Find {
    pub query: String,
    pub with: String,
    pub case: bool,
    pub whole: bool,
    pub all: bool,
    pub replace: bool,
    pub focus: bool,
    pub hits: Vec<(u32, i32, i32)>,
    pub at: usize,
    key: Option<(u64, u32, String, bool, bool, bool)>,
}

impl Find {
    pub fn refresh(&mut self, doc: &Doc) {
        let s = doc.sheet();
        let key = (doc.rev, if self.all { 0 } else { s }, self.query.clone(), self.case, self.whole, self.all);
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.key = Some(key);
        self.hits.clear();
        if self.query.is_empty() {
            return;
        }
        let fold = |t: String| if self.case { t } else { t.to_lowercase() };
        let q = fold(self.query.clone());
        let hit = |t: String| {
            let t = fold(t);
            if self.whole { t == q } else { t.contains(&q) }
        };
        for i in 0..doc.sheet_count() {
            if (!self.all && i != s) || !doc.visible(i) {
                continue;
            }
            let mut v: Vec<(i32, i32)> = doc.ws(i).sheet_data.cells().map(|(r, c, _)| (r, c)).collect();
            v.sort_unstable();
            self.hits.extend(v.into_iter().filter(|(r, c)| hit(doc.text(i, *r, *c)) || hit(doc.content(i, *r, *c))).map(|(r, c)| (i, r, c)));
        }
        self.at = self.at.min(self.hits.len().saturating_sub(1));
    }

    fn swap(&self, text: &str) -> String {
        if self.whole {
            return self.with.clone();
        }
        if self.case {
            return text.replace(&self.query, &self.with);
        }
        // Case-insensitive replace that keeps the untouched parts as they were.
        let (q, mut out, mut i) = (self.query.to_lowercase(), String::new(), 0);
        let idx: Vec<usize> = text.char_indices().map(|x| x.0).chain([text.len()]).collect();
        let n = self.query.chars().count();
        while i + 1 < idx.len() {
            if i + n < idx.len() && text[idx[i]..idx[i + n]].to_lowercase() == q {
                out.push_str(&self.with);
                i += n;
            } else {
                out.push_str(&text[idx[i]..idx[i + 1]]);
                i += 1;
            }
        }
        out
    }
}

impl App {
    pub fn replace_hits(&mut self, f: &Find, only: Option<usize>) {
        let mut done = 0;
        let depth = self.doc.undo_depth();
        let hits: Vec<_> = f.hits.iter().enumerate().filter(|(i, _)| only.is_none_or(|o| o == *i)).map(|x| *x.1).collect();
        for s in 0..self.doc.sheet_count() {
            let mut out = std::collections::HashMap::new();
            for (_, r, c) in hits.iter().filter(|h| h.0 == s) {
                let mut cell = self.doc.cell(s, *r, *c);
                let new = f.swap(&cell.text);
                // A hit only in the displayed value (e.g. a formula's result) has nothing to replace.
                if new != cell.text && !cell.is_spill {
                    cell.text = new;
                    out.insert((*r, *c), cell);
                    done += 1;
                }
            }
            if !out.is_empty() {
                let r = self.doc.tx(|t| Doc::write_cells(t, s, out));
                self.check(r);
            }
        }
        self.doc.join_since(depth);
        if only.is_none() {
            self.say(match done {
                0 => "Nothing to replace".to_string(),
                1 => "Replaced 1 cell".into(),
                n => format!("Replaced {n} cells"),
            });
        }
    }
}

fn find_panel(app: &mut App, ctx: &Context) {
    let Some(mut f) = app.find.take() else { return };
    let here = app.doc.sheet();
    f.refresh(&app.doc);
    let pal = app.pal();
    let mut open = true;
    let mut go: Option<i64> = None;
    egui::Area::new("find".into()).order(egui::Order::Foreground).anchor(Align2::RIGHT_TOP, vec2(-22.0, 176.0)).show(ctx, |ui| {
        Frame::popup(&ctx.global_style()).inner_margin(12.0).show(ui, |ui| {
            ui.set_width(330.0);
            ui.horizontal(|ui| {
                let mut lay = bidi_layouter;
                let r = ui.add(TextEdit::singleline(&mut f.query).hint_text("Find").desired_width(180.0).layouter(&mut lay));
                if std::mem::take(&mut f.focus) {
                    r.request_focus();
                }
                if r.changed() {
                    f.refresh(&app.doc);
                    f.at = 0;
                    go = Some(0);
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    go = Some(if ui.input(|i| i.modifiers.shift) { -1 } else { 1 });
                    r.request_focus();
                }
                let n = f.hits.len();
                ui.label(RichText::new(if f.query.is_empty() { String::new() } else if n == 0 { "None".into() } else { format!("{} of {n}", f.at + 1) }).size(11.5).color(pal.weak));
                row_end(ui, |ui| {
                    let b = |ui: &mut Ui, i: &str, t: &str| ui.add(Button::new(i).frame_when_inactive(false).min_size(vec2(24.0, 24.0))).on_hover_text(t).clicked();
                    if b(ui, ph::X, "Close (Esc)") {
                        open = false;
                    }
                    if b(ui, ph::CARET_DOWN, "Next (Enter)") {
                        go = Some(1);
                    }
                    if b(ui, ph::CARET_UP, "Previous (Shift+Enter)") {
                        go = Some(-1);
                    }
                });
            });
            if f.replace {
                ui.horizontal(|ui| {
                    let mut lay = bidi_layouter;
                    ui.add(TextEdit::singleline(&mut f.with).hint_text("Replace with").desired_width(180.0).layouter(&mut lay));
                    ui.add_enabled_ui(!f.hits.is_empty(), |ui| {
                        if ui.button("Replace").clicked() {
                            app.replace_hits(&f, Some(f.at));
                            f.refresh(&app.doc);
                            go = Some(0);
                        }
                        if ui.button("All").clicked() {
                            app.replace_hits(&f, None);
                        }
                    });
                });
            }
            ui.horizontal(|ui| {
                ui.checkbox(&mut f.case, "Match case");
                ui.checkbox(&mut f.whole, "Whole cell");
                ui.checkbox(&mut f.all, "All sheets");
            });
        });
    });
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        open = false;
    }
    if let (Some(d), false) = (go, f.hits.is_empty()) {
        let n = f.hits.len() as i64;
        f.at = (f.at as i64 + d).rem_euclid(n) as usize;
        let (s, r, c) = f.hits[f.at];
        if s != here {
            let _ = app.doc.m.set_selected_sheet(s);
        }
        app.select_cell(r, c);
    }
    if open {
        app.find = Some(f);
    } else {
        ctx.memory_mut(|m| m.stop_text_input());
    }
}

// ------------------------------------------------------------------ filter

pub fn open_filter(app: &mut App, col: i32, pos: Pos2) {
    let s = app.doc.sheet();
    let values = app.doc.filter_values(s, col);
    let id = app.doc.ws(s).sheet_id;
    let on = app.doc.filters.get(&id).and_then(|f| f.allowed.get(&col).cloned()).unwrap_or_else(|| values.iter().cloned().collect());
    app.grid.filter = Some(FilterPopup { col, pos, search: String::new(), values, on, fresh: true });
}

pub fn filter_popup(app: &mut App, ctx: &Context) {
    let Some(mut f) = app.grid.filter.take() else { return };
    let s = app.doc.sheet();
    let Some(range) = app.doc.filters.get(&app.doc.ws(s).sheet_id).map(|x| x.range) else { return };
    let mut close = false;
    let mut result: Option<Option<BTreeSet<String>>> = None;
    let r = egui::Area::new("filter".into()).order(egui::Order::Foreground).fixed_pos(f.pos).constrain(true).show(ctx, |ui| {
        Frame::popup(&ctx.global_style()).inner_margin(8.0).show(ui, |ui| {
            ui.set_width(236.0);
            for (asc, i, t) in [(true, ph::SORT_ASCENDING, "Sort A to Z"), (false, ph::SORT_DESCENDING, "Sort Z to A")] {
                if item(ui, i, t, "") {
                    let r = app.doc.sort(s, [range[0] + 1, range[1], range[2], range[3]], &[(range[1] + f.col, asc)]);
                    app.check(r);
                    let before = app.doc.filters.clone();
                    let r = app.doc.reapply_filter(s, before);
                    app.check(r);
                    close = true;
                }
            }
            ui.separator();
            let mut lay = bidi_layouter;
            ui.add(TextEdit::singleline(&mut f.search).hint_text("Search values").desired_width(222.0).layouter(&mut lay));
            let q = f.search.to_lowercase();
            let shown: Vec<String> = f.values.iter().filter(|v| v.to_lowercase().contains(&q)).cloned().collect();
            let mut all = !shown.is_empty() && shown.iter().all(|v| f.on.contains(v));
            if ui.checkbox(&mut all, if q.is_empty() { "All" } else { "All matches" }).changed() {
                for v in &shown {
                    if all { f.on.insert(v.clone()); } else { f.on.remove(v); }
                }
            }
            egui::ScrollArea::vertical().max_height(230.0).show_rows(ui, 24.0, shown.len(), |ui, r| {
                ui.set_min_width(222.0);
                for v in &shown[r] {
                    let mut on = f.on.contains(v);
                    let t = if v.is_empty() { "(blank)".into() } else { crate::bidi::visual(v) };
                    if ui.checkbox(&mut on, t).changed() {
                        if on { f.on.insert(v.clone()); } else { f.on.remove(v); }
                    }
                }
            });
            ui.add_space(6.0);
            row_end(ui, |ui| {
                // While searching, Apply keeps just the ticked matches, as in Excel.
                let keep: BTreeSet<String> = if q.is_empty() { f.on.clone() } else { shown.iter().filter(|v| f.on.contains(*v)).cloned().collect() };
                if primary(ui, "Apply", !keep.is_empty()) {
                    let everything = f.values.iter().all(|v| keep.contains(v));
                    result = Some(if everything { None } else { Some(keep) });
                }
                if ui.button("Clear").clicked() {
                    result = Some(None);
                }
            });
        });
    });
    let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !r.response.rect.contains(p)));
    if (outside && !f.fresh) || ctx.input(|i| i.key_pressed(Key::Escape)) {
        close = true;
    }
    f.fresh = false;
    if let Some(v) = result {
        let r = app.doc.set_filter(s, f.col, v);
        app.check(r);
    } else if !close {
        app.grid.filter = Some(f);
    }
}

