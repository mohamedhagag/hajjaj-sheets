//! Everything around the sheet: title row, ribbon, formula bar, sheet tabs, status bar.

use std::time::Instant;

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Button, Color32, Context, FontId, Frame, Key, Layout, Margin, Panel,
    Popup, PopupCloseBehavior, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextEdit, TextFormat, Ui,
};
use egui_phosphor::regular as ph;
use ironcalc_base::types::{HorizontalAlignment as H, VerticalAlignment as V};

use crate::app::{App, Cmd, Dir, Merge};
use crate::bidi;
use crate::dialogs::{cf_menu, Dialog};
use crate::refs::range_name;
use crate::theme::{semibold, Pal};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Home,
    Insert,
    Formulas,
    Data,
    View,
}

pub const FORMATS: &[(&str, &str, &str)] = &[
    ("General", "general", "1234.5"),
    ("Number", "#,##0.00", "1,234.50"),
    ("Whole number", "#,##0", "1,235"),
    ("Dollar", "$#,##0.00", "$1,234.50"),
    ("Euro", "[$€-407]#,##0.00", "€1,234.50"),
    ("Riyal", "#,##0.00 \"ر.س\"", "1,234.50 ر.س"),
    ("Accounting", "_(* #,##0.00_);_(* (#,##0.00);_(* \"-\"??_);_(@_)", "1,234.50"),
    ("Percent", "0.00%", "12.50%"),
    ("Short date", "yyyy-mm-dd", "2026-12-31"),
    ("Long date", "d mmmm yyyy", "31 December 2026"),
    ("Time", "h:mm AM/PM", "1:30 PM"),
    ("Fraction", "# ?/?", "1/2"),
    ("Scientific", "0.00E+00", "1.23E+03"),
    ("Text", "@", "as typed"),
];

// ------------------------------------------------------------------- widgets

/// A menu row: icon, label, shortcut. True when chosen.
pub fn item(ui: &mut Ui, icon: &str, text: &str, key: &str) -> bool {
    row(ui, icon, text, key, None).clicked()
}

fn row(ui: &mut Ui, icon: &str, text: &str, key: &str, icon_color: Option<Color32>) -> Response {
    let v = ui.visuals().clone();
    let text = bidi::visual(text);
    let f = FontId::proportional(13.0);
    let tw = ui.painter().layout_no_wrap(text.clone(), f.clone(), v.text_color()).size().x;
    let kw = if key.is_empty() { 0.0 } else { ui.painter().layout_no_wrap(key.into(), FontId::proportional(11.5), v.text_color()).size().x + 24.0 };
    let w = (tw + kw + 46.0).max(ui.available_width().min(400.0));
    let (r, resp) = ui.allocate_exact_size(vec2(w, 27.0), Sense::click());
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, 5.0, v.widgets.hovered.bg_fill);
    }
    let weak = v.weak_text_color.unwrap_or(v.text_color());
    let y = r.center().y;
    ui.painter().text(pos2(r.left() + 16.0, y), Align2::CENTER_CENTER, icon, FontId::proportional(16.0), icon_color.unwrap_or(weak));
    ui.painter().text(pos2(r.left() + 34.0, y), Align2::LEFT_CENTER, &text, f, v.text_color());
    ui.painter().text(pos2(r.right() - 9.0, y), Align2::RIGHT_CENTER, key, FontId::proportional(11.5), weak);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &text));
    resp
}

pub fn sub(ui: &mut Ui, icon: &str, text: &str, add: impl FnOnce(&mut Ui)) {
    let resp = row(ui, icon, text, ph::CARET_RIGHT, None);
    egui::containers::menu::SubMenu::new().show(ui, &resp, |ui| {
        ui.set_min_width(210.0);
        add(ui);
    });
}

fn tool(ui: &mut Ui, icon: &str, tip: &str, on: bool) -> Response {
    tool_w(ui, icon, tip, on, 28.0)
}

fn tool_w(ui: &mut Ui, icon: &str, tip: &str, on: bool, w: f32) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    let v = &ui.visuals().widgets;
    let accent = ui.visuals().hyperlink_color;
    if on || resp.is_pointer_button_down_on() {
        ui.painter().rect_filled(r, 6.0, v.active.bg_fill);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 6.0, v.hovered.bg_fill);
    }
    let col = if !ui.is_enabled() { ui.visuals().weak_text_color().gamma_multiply(0.45) } else if on { accent } else { v.inactive.fg_stroke.color };
    ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, FontId::proportional(17.0), col);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip));
    resp.on_hover_text(tip)
}

/// Icon over a label, two rows tall.
fn big(ui: &mut Ui, icon: &str, label: &str, tip: &str, on: bool, arrow: bool) -> Response {
    let f = FontId::proportional(11.5);
    let label = if arrow { format!("{label} {}", ph::CARET_DOWN) } else { label.to_string() };
    let tw = ui.painter().layout_no_wrap(label.clone(), f.clone(), Color32::WHITE).size().x;
    let (r, resp) = ui.allocate_exact_size(vec2((tw + 14.0).max(48.0), 60.0), Sense::click());
    let v = &ui.visuals().widgets;
    let accent = ui.visuals().hyperlink_color;
    if on || resp.is_pointer_button_down_on() {
        ui.painter().rect_filled(r, 7.0, v.active.bg_fill);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 7.0, v.hovered.bg_fill);
    }
    ui.painter().text(pos2(r.center().x, r.top() + 21.0), Align2::CENTER_CENTER, icon, FontId::proportional(23.0), accent);
    ui.painter().text(pos2(r.center().x, r.bottom() - 13.0), Align2::CENTER_CENTER, &label, f, v.inactive.fg_stroke.color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip));
    resp.on_hover_text(tip)
}

fn drop(resp: &Response, stay: bool, add: impl FnOnce(&mut Ui)) {
    Popup::menu(resp)
        .close_behavior(if stay { PopupCloseBehavior::CloseOnClickOutside } else { PopupCloseBehavior::CloseOnClick })
        .gap(3.0)
        .show(|ui| {
            ui.set_min_width(190.0);
            add(ui)
        });
}

fn sep(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, 60.0), Sense::hover());
    ui.painter().vline(r.center().x, r.y_range().shrink(5.0), ui.visuals().window_stroke);
}

/// Two stacked rows of small tools.
fn rows(app: &mut App, ui: &mut Ui, a: impl FnOnce(&mut App, &mut Ui), b: impl FnOnce(&mut App, &mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 4.0);
        ui.horizontal(|ui| a(app, ui));
        ui.horizontal(|ui| b(app, ui));
    });
}

/// Theme and standard colours. Returns the engine's colour notation.
pub fn palette(ui: &mut Ui, theme: &ironcalc_base::types::Theme, none: &str, custom: &str) -> Option<String> {
    let mut out = None;
    ui.set_min_width(218.0);
    if item(ui, ph::PROHIBIT, none, "") {
        out = Some(String::new());
        ui.close();
    }
    let sw = |ui: &mut Ui, c: Color32, tip: String| {
        let (r, resp) = ui.allocate_exact_size(vec2(19.0, 17.0), Sense::click());
        ui.painter().rect(r, 3.0, c, Stroke::new(if resp.hovered() { 2.0 } else { 0.5 }, if resp.hovered() { ui.visuals().hyperlink_color } else { ui.visuals().weak_text_color().gamma_multiply(0.5) }), StrokeKind::Inside);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &tip));
        resp.on_hover_text(tip).clicked()
    };
    ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
    ui.add_space(3.0);
    for tint in [0.0, 0.8, 0.6, 0.4, -0.25, -0.5] {
        ui.horizontal(|ui| {
            for i in 0..10 {
                // White and light grey only go darker, black only lighter.
                let t = match i {
                    0 if tint > 0.0 => -(0.05 + (0.8 - tint) * 0.5),
                    0 => tint * 1.0,
                    1 if tint < 0.0 => 0.15 - tint * 0.2,
                    1 => tint * 0.6,
                    _ => tint,
                };
                if let Some(c) = crate::grid::hex(&theme.resolve(i, t)) {
                    if sw(ui, c, format!("Theme colour {}", i + 1)) {
                        out = Some(if t == 0.0 { format!("[{i}, 0.0]") } else { format!("[{i}, {t:.2}]") });
                        ui.close();
                    }
                }
            }
        });
    }
    ui.add_space(5.0);
    ui.horizontal(|ui| {
        for h in ["#C00000", "#FF0000", "#FFC000", "#FFFF00", "#92D050", "#00B050", "#00B0F0", "#0070C0", "#002060", "#7030A0"] {
            if sw(ui, crate::grid::hex(h).unwrap(), h.into()) {
                out = Some(h.into());
                ui.close();
            }
        }
    });
    ui.add_space(5.0);
    ui.horizontal(|ui| {
        let id = ui.id().with("custom");
        let mut t: String = ui.data_mut(|d| d.get_temp(id)).unwrap_or_else(|| if custom.starts_with('#') { custom.into() } else { "#336699".into() });
        ui.add(TextEdit::singleline(&mut t).desired_width(78.0).char_limit(7));
        let c = crate::grid::hex(&t).filter(|_| t.len() == 7);
        let (r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
        ui.painter().rect_filled(r, 4.0, c.unwrap_or(Color32::TRANSPARENT));
        if ui.add_enabled(c.is_some(), Button::new("Use colour")).clicked() {
            out = Some(t.to_uppercase());
            ui.close();
        }
        ui.data_mut(|d| d.insert_temp(id, t));
    });
    out
}

// --------------------------------------------------------------------- top

pub fn top(app: &mut App, ui: &mut Ui) {
    let pal = app.pal();
    Panel::top("title").exact_size(42.0).show_separator_line(false).frame(Frame::new().fill(pal.chrome).inner_margin(Margin::symmetric(10, 5))).show(ui, |ui| {
        ui.horizontal_centered(|ui| title(app, ui, &pal));
    });
    Panel::top("ribbon").exact_size(76.0).show_separator_line(false).frame(Frame::new().fill(pal.chrome).inner_margin(Margin { left: 8, right: 8, top: 0, bottom: 6 })).show(ui, |ui| {
        Frame::new().fill(pal.surface).corner_radius(9.0).stroke(Stroke::new(1.0, pal.line)).inner_margin(Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(61.0);
            egui::ScrollArea::horizontal().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    match app.tab {
                        Tab::Home => home(app, ui, &pal),
                        Tab::Insert => insert(app, ui),
                        Tab::Formulas => formulas(app, ui),
                        Tab::Data => data(app, ui),
                        Tab::View => view(app, ui),
                    }
                });
            });
        });
    });
    if let Some(n) = app.notice.clone() {
        Panel::top("notice").show_separator_line(false).frame(Frame::new().fill(pal.accent_soft).inner_margin(Margin::symmetric(14, 5))).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ph::INFO).size(16.0).color(pal.accent));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if tool(ui, ph::X, "Dismiss", false).clicked() {
                        app.notice = None;
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(n).truncate()));
                });
            });
        });
    }
    Panel::top("formula").exact_size(34.0).show_separator_line(false).frame(Frame::new().fill(pal.surface).inner_margin(Margin::symmetric(8, 3)).stroke(Stroke::new(1.0, pal.line))).show(ui, |ui| {
        ui.horizontal_centered(|ui| formula_bar(app, ui, &pal));
    });
}

fn title(app: &mut App, ui: &mut Ui, pal: &Pal) {
    let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
    logo(ui.painter(), r, pal);
    ui.add_space(2.0);
    let file = ui.add(Button::new(RichText::new("File").family(semibold())).frame(false));
    drop(&file, false, |ui| {
        ui.set_min_width(250.0);
        for (i, t, k, c) in [
            (ph::FILE_PLUS, "New", "Ctrl+N", Cmd::New),
            (ph::FOLDER_OPEN, "Open…", "Ctrl+O", Cmd::Open(None)),
        ] {
            if item(ui, i, t, k) {
                app.cmds.push(c);
            }
        }
        let recent = app.settings.recent.clone();
        if !recent.is_empty() {
            sub(ui, ph::CLOCK_COUNTER_CLOCKWISE, "Open recent", |ui| {
                for p in recent {
                    let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
                    if row(ui, ph::FILE_XLS, &name, "", None).on_hover_text(p.to_string_lossy()).clicked() {
                        app.cmds.push(Cmd::Open(Some(p)));
                    }
                }
            });
        }
        ui.separator();
        for (i, t, k, c) in [
            (ph::FLOPPY_DISK, "Save", "Ctrl+S", Cmd::Save),
            (ph::FLOPPY_DISK_BACK, "Save as…", "Ctrl+Shift+S", Cmd::SaveAs),
            (ph::FILE_CSV, "Export sheet as CSV…", "", Cmd::ExportCsv),
        ] {
            if item(ui, i, t, k) {
                app.cmds.push(c);
            }
        }
        ui.separator();
        if item(ui, ph::KEYBOARD, "Keyboard shortcuts", "") {
            app.cmds.push(Cmd::Dlg(Dialog::Shortcuts));
        }
        if app.updates.is_some() {
            if crate::register::available() && item(ui, ph::FILE_XLS, "Open Excel and CSV files with this app", "") {
                app.cmds.push(Cmd::MakeDefault);
            }
            if item(ui, ph::ARROW_CIRCLE_UP, "Check for updates", crate::update::VERSION) {
                app.cmds.push(Cmd::CheckUpdates);
            }
            if item(ui, if app.settings.no_auto_update { " " } else { ph::CHECK }, "Update automatically", "") {
                app.cmds.push(Cmd::AutoUpdate);
            }
        }
        if item(ui, ph::SIGN_OUT, "Quit", "") {
            app.cmds.push(Cmd::Quit);
        }
    });
    for (t, n) in [(Tab::Home, "Home"), (Tab::Insert, "Insert"), (Tab::Formulas, "Formulas"), (Tab::Data, "Data"), (Tab::View, "View")] {
        let on = app.tab == t;
        let text = RichText::new(n).family(if on { semibold() } else { egui::FontFamily::Proportional }).color(if on { pal.accent } else { pal.text });
        ui.add_space(6.0);
        let r = ui.add(Button::new(text).frame(false));
        if on {
            ui.painter().hline(r.rect.x_range(), r.rect.bottom() + 1.0, Stroke::new(2.0, pal.accent));
        }
        if r.clicked() {
            app.tab = t;
        }
    }
    ui.add_space(8.0);
    for (i, tip, c, ok) in [
        (ph::FLOPPY_DISK, "Save (Ctrl+S)", Cmd::Save, true),
        (ph::ARROW_U_UP_LEFT, "Undo (Ctrl+Z)", Cmd::Undo, app.doc.can_undo()),
        (ph::ARROW_U_UP_RIGHT, "Redo (Ctrl+Y)", Cmd::Redo, app.doc.can_redo()),
    ] {
        ui.add_enabled_ui(ok, |ui| {
            if tool(ui, i, tip, false).clicked() {
                app.cmds.push(c);
            }
        });
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if tool(ui, if pal.dark { ph::SUN } else { ph::MOON }, if pal.dark { "Light mode" } else { "Dark mode" }, false).clicked() {
            app.cmds.push(Cmd::Dark);
        }
        if tool(ui, ph::MAGNIFYING_GLASS, "Find and replace (Ctrl+F)", false).clicked() {
            app.cmds.push(Cmd::Find { replace: true });
        }
        ui.add_space(8.0);
        if let Some(v) = app.updated.clone() {
            let b = Button::new(RichText::new("Restart to update").color(pal.surface)).fill(pal.accent);
            if ui.add(b).on_hover_text(format!("Version {v} is installed")).clicked() {
                app.cmds.push(Cmd::Restart);
            }
            ui.add_space(4.0);
        }
        if app.doc.dirty() {
            ui.label(RichText::new("Not saved").size(11.5).color(pal.weak));
        }
        ui.add(egui::Label::new(RichText::new(bidi::visual(&app.doc.name)).family(semibold())).truncate());
    });
}

fn logo(p: &egui::Painter, r: Rect, pal: &Pal) {
    p.rect_filled(r, 7.0, pal.accent);
    let s = r.shrink(4.0);
    // The app icon: an "H" made of cells, with the middle one selected.
    let c = s.width() / 3.0;
    for (x, y) in (0..9).map(|i| (i % 3, i / 3)) {
        let m = s.min + vec2(x as f32 * c, y as f32 * c) + vec2(0.5, 0.5);
        let fill = match (x, y) {
            (1, 1) => Color32::from_rgb(0xFF, 0xC5, 0x3D),
            (1, _) => pal.surface.gamma_multiply(0.25),
            _ => pal.surface,
        };
        p.rect_filled(Rect::from_min_size(m, vec2(c - 1.0, c - 1.0)), 1.0, fill);
    }
}

fn formula_bar(app: &mut App, ui: &mut Ui, pal: &Pal) {
    let sel = app.sel();
    let v = app.view();
    let s = app.doc.sheet();
    let label = {
        let one = app.doc.ws(s).merged_cell_containing(sel[0], sel[1]).is_some_and(|m| [m.row, m.column, m.last_row(), m.last_column()] == sel);
        let r = if one || app.grid.drag == crate::grid::Drag::None { [v.active.0, v.active.1, v.active.0, v.active.1] } else { sel };
        let full = format!("{}!{}", crate::app::quote(&app.doc.ws(s).name), crate::app::absolute(sel));
        let named = app.doc.m.get_defined_name_list().into_iter().find(|n| n.2.trim_start_matches('=') == full);
        if r == sel || app.grid.drag != crate::grid::Drag::None { named.map_or(range_name(r), |n| n.0) } else { named.map_or(range_name(r), |n| n.0) }
    };
    let mut text = app.name_box.clone().unwrap_or(label);
    let r = ui.add(TextEdit::singleline(&mut text).desired_width(96.0).horizontal_align(Align::Center).frame(Frame::new().fill(pal.hover).corner_radius(6.0).inner_margin(Margin::symmetric(6, 4)))).on_hover_text("Go to a cell or range, or name the selection");
    if r.gained_focus() {
        app.name_box = Some(text.clone());
        let mut st = TextEdit::load_state(ui.ctx(), r.id).unwrap_or_default();
        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()))));
        st.store(ui.ctx(), r.id);
    } else if r.has_focus() {
        app.name_box = Some(text.clone());
    }
    if r.lost_focus() {
        if ui.input(|i| i.key_pressed(Key::Enter)) {
            app.cmds.push(Cmd::Goto(text));
        }
        app.name_box = None;
    }
    let names = tool_w(ui, ph::CARET_DOWN, "Names in this workbook", false, 18.0);
    drop(&names, false, |ui| {
        for n in app.doc.m.get_defined_name_list().into_iter().filter(|n| !n.0.starts_with("_xlnm")) {
            if item(ui, ph::TAG, &n.0, &n.2) {
                app.cmds.push(Cmd::Goto(n.0));
            }
        }
        if item(ui, ph::LIST_BULLETS, "Manage names…", "") {
            app.cmds.push(Cmd::Dlg(Dialog::names()));
        }
    });
    ui.separator();
    let ctx = ui.ctx().clone();
    ui.add_enabled_ui(app.edit.is_some(), |ui| {
        if tool_w(ui, ph::X, "Cancel (Esc)", false, 24.0).clicked() {
            if let Some(e) = app.edit.take() {
                let _ = app.doc.m.set_selected_sheet(e.sheet);
            }
        }
        if tool_w(ui, ph::CHECK, "Enter", false, 24.0).clicked() {
            app.commit(&ctx);
        }
    });
    if tool_w(ui, ph::FUNCTION, "Insert a function", false, 24.0).clicked() {
        app.cmds.push(Cmd::Dlg(Dialog::functions()));
    }
    ui.separator();
    let fmt = TextFormat { font_id: FontId::proportional(13.5), color: pal.text, ..Default::default() };
    let w = ui.available_width();
    if app.edit.is_some() {
        let (r, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
        let line = ui.fonts_mut(|f| f.row_height(&fmt.font_id));
        let r = r.with_min_y(r.center().y - line / 2.0);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(Layout::top_down(Align::Min)));
        egui::ScrollArea::vertical().max_height(r.height()).id_salt("bar").show(&mut child, |ui| {
            app.text_field(ui, true, fmt, w);
        });
    } else {
        let t = app.doc.content(s, v.active.0, v.active.1).replace('\n', " ⏎ ");
        let (r, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
        let mut job = egui::text::LayoutJob::default();
        let t: String = t.chars().take(1000).collect();
        bidi::append_line(&mut job, &t, bidi::is_rtl(&t), &fmt);
        job.wrap = egui::text::TextWrapping::truncate_at_width(w);
        let g = ui.fonts_mut(|f| f.layout_job(job));
        let y = r.center().y - g.size().y / 2.0;
        ui.painter().galley(pos2(r.left(), y), g, pal.text);
        if resp.on_hover_cursor(egui::CursorIcon::Text).clicked() && app.dialog.is_none() {
            app.start_edit(None, false);
            app.edit.as_mut().unwrap().in_bar = true;
        }
    }
}

// ------------------------------------------------------------------- ribbon

fn go(app: &mut App, r: Response, c: Cmd) {
    if r.clicked() {
        app.cmds.push(c);
    }
}

fn home(app: &mut App, ui: &mut Ui, pal: &Pal) {
    let s = app.doc.sheet();
    let (r, c) = app.view().active;
    let st = app.doc.style_of(s, r, c);
    let theme = app.doc.m.get_theme();
    let al = st.alignment.clone().unwrap_or_default();

    let b = big(ui, ph::CLIPBOARD_TEXT, "Paste", "Paste (Ctrl+V)", false, true);
    drop(&b, false, |ui| {
        for (i, (icon, t, k)) in [
            (ph::CLIPBOARD_TEXT, "Paste", "Ctrl+V"),
            (ph::NUMBER_SQUARE_ONE, "Values only", "Ctrl+Shift+V"),
            (ph::PAINT_BRUSH, "Formatting only", ""),
            (ph::SWAP, "Transpose rows and columns", ""),
        ].into_iter().enumerate() {
            if item(ui, icon, t, k) {
                app.cmds.push(Cmd::Paste(i as u8));
            }
        }
    });
    let painting = app.painter.is_some();
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 4.0);
        ui.horizontal(|ui| {
            let x = tool(ui, ph::SCISSORS, "Cut (Ctrl+X)", false);
            go(app, x, Cmd::Cut);
            let x = tool(ui, ph::COPY, "Copy (Ctrl+C)", false);
            go(app, x, Cmd::Copy);
        });
        let x = tool(ui, ph::PAINT_BRUSH, "Copy formatting: click here, then select where to apply it", painting);
        go(app, x, Cmd::Painter);
    });
    sep(ui);

    // Font
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 4.0);
        ui.horizontal(|ui| {
            let fam = picker(ui, &st.font.name, 134.0);
            drop(&fam, true, |ui| font_menu(app, ui));
            let size = picker(ui, &st.font.sz.to_string(), 58.0);
            drop(&size, false, |ui| {
                ui.set_min_width(60.0);
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for n in [8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72] {
                        if ui.add(Button::selectable(n == st.font.sz, n.to_string()).min_size(vec2(56.0, 24.0))).clicked() {
                            app.cmds.push(Cmd::Style("font.size", n.to_string()));
                        }
                    }
                });
            });
            let x = tool(ui, ph::TEXT_AA, "Larger text", false);
            go(app, x, Cmd::Style("font.size_delta", "1".into()));
            let x = tool_w(ui, ph::TEXT_T, "Smaller text", false, 26.0);
            go(app, x, Cmd::Style("font.size_delta", "-1".into()));
        });
        ui.horizontal(|ui| {
            for (i, t, k, on) in [
                (ph::TEXT_B, "Bold (Ctrl+B)", "font.b", st.font.b),
                (ph::TEXT_ITALIC, "Italic (Ctrl+I)", "font.i", st.font.i),
                (ph::TEXT_UNDERLINE, "Underline (Ctrl+U)", "font.u", st.font.u),
                (ph::TEXT_STRIKETHROUGH, "Strikethrough", "font.strike", st.font.strike),
            ] {
                let x = tool(ui, i, t, on);
                go(app, x, Cmd::Toggle(k));
            }
            let x = tool_w(ui, ph::GRID_FOUR, "Borders", false, 28.0);
            drop(&x, true, |ui| {
                for (i, t, k) in [
                    (ph::GRID_FOUR, "All borders", "All"),
                    (ph::SQUARE, "Outside border", "Outer"),
                    (ph::BOUNDING_BOX, "Thick outside border", "Thick"),
                    (ph::GRID_NINE, "Inside borders", "Inner"),
                    (ph::ARROW_LINE_UP, "Top border", "Top"),
                    (ph::ARROW_LINE_DOWN, "Bottom border", "Bottom"),
                    (ph::EQUALS, "Double bottom border", "Double"),
                    (ph::ARROW_LINE_LEFT, "Left border", "Left"),
                    (ph::ARROW_LINE_RIGHT, "Right border", "Right"),
                    (ph::PROHIBIT, "No borders", "None"),
                ] {
                    if item(ui, i, t, "") {
                        app.cmds.push(Cmd::Border(k));
                        ui.close();
                    }
                }
                ui.separator();
                sub(ui, ph::PENCIL_SIMPLE_LINE, "Border colour", |ui| {
                    if let Some(c) = palette(ui, &theme, "Automatic", &app.border_color) {
                        app.border_color = if c.starts_with('#') { c } else if c.is_empty() { "#000000".into() } else {
                            ironcalc_base::types::Color::from_param(&c).map(|c| c.to_rgb(&theme)).unwrap_or("#000000".into())
                        };
                    }
                });
            });
            let fill = app.fill_color.clone();
            if let Some(c) = color_button(app, ui, ph::PAINT_BUCKET, "Fill colour", "fill.color", &fill, "No fill") {
                app.fill_color = c;
            }
            let font = app.font_color.clone();
            if let Some(c) = color_button(app, ui, ph::TEXT_A_UNDERLINE, "Text colour", "font.color", &font, "Automatic") {
                app.font_color = c;
            }
        });
    });
    sep(ui);

    // Alignment
    rows(
        app,
        ui,
        |app, ui| {
            for (i, t, v, on) in [
                (ph::ALIGN_TOP_SIMPLE, "Align to the top", "top", al.vertical == V::Top),
                (ph::ALIGN_CENTER_VERTICAL_SIMPLE, "Align to the middle", "center", al.vertical == V::Center),
                (ph::ALIGN_BOTTOM_SIMPLE, "Align to the bottom", "bottom", al.vertical == V::Bottom),
            ] {
                let x = tool(ui, i, t, on);
                go(app, x, Cmd::Style("alignment.vertical", v.into()));
            }
            let x = tool(ui, ph::ARROW_ELBOW_DOWN_LEFT, "Wrap text", al.wrap_text);
            go(app, x, Cmd::Toggle("alignment.wrap_text"));
        },
        |app, ui| {
            for (i, t, v, h) in [
                (ph::TEXT_ALIGN_LEFT, "Align left", "left", H::Left),
                (ph::TEXT_ALIGN_CENTER, "Center", "center", H::Center),
                (ph::TEXT_ALIGN_RIGHT, "Align right", "right", H::Right),
            ] {
                let on = al.horizontal == h;
                let x = tool(ui, i, t, on);
                go(app, x, Cmd::Style("alignment.horizontal", if on { "general".into() } else { v.into() }));
            }
            let rtl = app.doc.rtl.contains(&app.doc.ws(s).sheet_id);
            let x = tool(ui, ph::PARAGRAPH, "Right-to-left sheet", rtl);
            go(app, x, Cmd::Rtl);
        },
    );
    let merged = app.doc.ws(s).merged_cell_containing(r, c).is_some();
    let x = big(ui, ph::ARROWS_MERGE, "Merge", "Merge or split cells", merged, true);
    drop(&x, false, |ui| {
        for (i, t, c) in [
            (ph::TEXT_ALIGN_CENTER, "Merge and center", Cmd::Merge(Merge::Center)),
            (ph::ARROWS_MERGE, "Merge cells", Cmd::Merge(Merge::Cells)),
            (ph::ROWS, "Merge each row", Cmd::Merge(Merge::Across)),
            (ph::ARROWS_SPLIT, "Unmerge cells", Cmd::Unmerge),
            (ph::SPLIT_HORIZONTAL, "Split text to columns…", Cmd::Dlg(Dialog::split())),
        ] {
            if item(ui, i, t, "") {
                app.cmds.push(c);
            }
        }
    });
    sep(ui);

    // Number
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 4.0);
        let label = FORMATS.iter().find(|f| f.1.eq_ignore_ascii_case(&st.num_fmt)).map_or("Custom", |f| f.0);
        let x = picker(ui, label, 146.0);
        drop(&x, false, |ui| {
            for (n, f, ex) in FORMATS {
                if item(ui, if *f == st.num_fmt { ph::CHECK } else { " " }, n, &bidi::visual(ex)) {
                    app.cmds.push(Cmd::Style("num_fmt", f.to_string()));
                }
            }
            ui.separator();
            if item(ui, ph::SLIDERS_HORIZONTAL, "More formats…", "Ctrl+1") {
                app.cmds.push(Cmd::Dlg(Dialog::format()));
            }
        });
        ui.horizontal(|ui| {
            for (i, t, c) in [
                (ph::CURRENCY_DOLLAR, "Currency", Cmd::Style("num_fmt", "$#,##0.00".into())),
                (ph::PERCENT, "Percent", Cmd::Style("num_fmt", "0%".into())),
                (ph::QUOTES, "Thousands separator", Cmd::Style("num_fmt", "#,##0.00".into())),
            ] {
                let x = tool(ui, i, t, false);
                go(app, x, c);
            }
            for (t, tip, d) in [(".0+", "More decimals", 1), (".0−", "Fewer decimals", -1)] {
                let x = ui.add(Button::new(RichText::new(t).size(12.0)).frame_when_inactive(false).min_size(vec2(28.0, 28.0))).on_hover_text(tip);
                go(app, x, Cmd::Decimals(d));
            }
        });
    });
    sep(ui);

    let x = big(ui, ph::TRAFFIC_SIGNAL, "Highlight", "Conditional formatting", false, true);
    drop(&x, false, |ui| cf_menu(app, ui));

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 4.0);
        for (icon, label, list) in [
            (ph::PLUS_SQUARE, "Insert", vec![
                (ph::ROWS_PLUS_TOP, "Rows above", Cmd::Insert { rows: true, after: false }),
                (ph::ROWS_PLUS_BOTTOM, "Rows below", Cmd::Insert { rows: true, after: true }),
                (ph::COLUMNS_PLUS_LEFT, "Columns before", Cmd::Insert { rows: false, after: false }),
                (ph::COLUMNS_PLUS_RIGHT, "Columns after", Cmd::Insert { rows: false, after: true }),
                (ph::ARROW_LINE_DOWN, "Cells, shift the rest down", Cmd::InsertCells { down: true }),
                (ph::ARROW_LINE_RIGHT, "Cells, shift the rest along", Cmd::InsertCells { down: false }),
                (ph::FILE_PLUS, "Sheet", Cmd::NewSheet),
            ]),
            (ph::MINUS_SQUARE, "Delete", vec![
                (ph::ROWS, "Rows", Cmd::Delete { rows: true }),
                (ph::COLUMNS, "Columns", Cmd::Delete { rows: false }),
                (ph::ARROW_LINE_UP, "Cells, shift the rest up", Cmd::DeleteCells { up: true }),
                (ph::ARROW_LINE_LEFT, "Cells, shift the rest back", Cmd::DeleteCells { up: false }),
                (ph::FILE_X, "Sheet", Cmd::DeleteSheet(s)),
            ]),
        ] {
            let x = labeled(ui, icon, label);
            drop(&x, false, |ui| {
                for (i, t, c) in list {
                    if item(ui, i, t, "") {
                        app.cmds.push(c);
                    }
                }
            });
        }
    });
    let (rh, cw) = (app.grid.rows.size(r) * 0.75, app.grid.cols.size(c) / 7.0);
    let x = big(ui, ph::TABLE, "Size", "Row height, column width, hide and show", false, true);
    drop(&x, false, |ui| {
        for (i, t, c) in [
            (ph::ARROWS_VERTICAL, "Row height…", Cmd::Dlg(Dialog::Size { rows: true, value: format!("{rh:.2}") })),
            (ph::ARROWS_IN_LINE_VERTICAL, "Fit row height", Cmd::AutofitRows),
            (ph::ARROWS_HORIZONTAL, "Column width…", Cmd::Dlg(Dialog::Size { rows: false, value: format!("{cw:.2}") })),
            (ph::ARROWS_IN_LINE_HORIZONTAL, "Fit column width", Cmd::AutofitCols),
            (ph::EYE_SLASH, "Hide rows", Cmd::Hide { rows: true, hide: true }),
            (ph::EYE, "Unhide rows", Cmd::Hide { rows: true, hide: false }),
            (ph::EYE_SLASH, "Hide columns", Cmd::Hide { rows: false, hide: true }),
            (ph::EYE, "Unhide columns", Cmd::Hide { rows: false, hide: false }),
        ] {
            if item(ui, i, t, "") {
                app.cmds.push(c);
            }
        }
    });
    sep(ui);
    sum_button(app, ui);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 4.0);
        let x = labeled(ui, ph::ARROW_FAT_LINES_DOWN, "Fill");
        drop(&x, false, |ui| fill_menu(app, ui));
        let x = labeled(ui, ph::ERASER, "Clear");
        drop(&x, false, |ui| {
            for (i, t, c) in [
                (ph::BACKSPACE, "Contents", Cmd::ClearContents),
                (ph::PAINT_BRUSH, "Formatting", Cmd::ClearFormats),
                (ph::ERASER, "Everything", Cmd::ClearAll),
            ] {
                if item(ui, i, t, "") {
                    app.cmds.push(c);
                }
            }
        });
    });
    let _ = pal;
}

fn fill_menu(app: &mut App, ui: &mut Ui) {
    for (i, t, k, c) in [
        (ph::ARROW_DOWN, "Down", "Ctrl+D", Cmd::Fill(Dir::Down)),
        (ph::ARROW_RIGHT, "Right", "Ctrl+R", Cmd::Fill(Dir::Right)),
        (ph::ARROW_UP, "Up", "", Cmd::Fill(Dir::Up)),
        (ph::ARROW_LEFT, "Left", "", Cmd::Fill(Dir::Left)),
        (ph::LIST_NUMBERS, "Number 1, 2, 3…", "", Cmd::NumberRows),
        (ph::STEPS, "Series…", "", Cmd::Dlg(Dialog::series())),
    ] {
        if item(ui, i, t, k) {
            app.cmds.push(c);
        }
    }
}

fn sum_button(app: &mut App, ui: &mut Ui) {
    let x = big(ui, ph::SIGMA, "Total", "Add up the numbers (Alt+=)", false, true);
    drop(&x, false, |ui| {
        for (i, t, f) in [
            (ph::SIGMA, "Sum", "SUM"),
            (ph::DIVIDE, "Average", "AVERAGE"),
            (ph::HASH, "Count numbers", "COUNT"),
            (ph::ARROW_LINE_UP, "Largest", "MAX"),
            (ph::ARROW_LINE_DOWN, "Smallest", "MIN"),
        ] {
            if item(ui, i, t, if f == "SUM" { "Alt+=" } else { "" }) {
                app.cmds.push(Cmd::AutoSum(f));
            }
        }
    });
}

/// A small icon + label button with a menu.
fn labeled(ui: &mut Ui, icon: &str, label: &str) -> Response {
    let f = FontId::proportional(12.5);
    let g = ui.painter().layout_no_wrap(label.into(), f.clone(), Color32::WHITE);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 52.0, 28.0), Sense::click());
    let v = ui.visuals().clone();
    if resp.hovered() {
        ui.painter().rect_filled(r, 6.0, v.widgets.hovered.bg_fill);
    }
    ui.painter().text(pos2(r.left() + 15.0, r.center().y), Align2::CENTER_CENTER, icon, FontId::proportional(17.0), v.text_color());
    ui.painter().text(pos2(r.left() + 29.0, r.center().y), Align2::LEFT_CENTER, label, f, v.text_color());
    ui.painter().text(pos2(r.right() - 11.0, r.center().y), Align2::CENTER_CENTER, ph::CARET_DOWN, FontId::proportional(10.0), v.weak_text_color());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    resp
}

/// A combo-box-looking button.
fn picker(ui: &mut Ui, text: &str, w: f32) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    let v = ui.visuals().clone();
    let line = if resp.hovered() { v.hyperlink_color } else { v.window_stroke.color };
    ui.painter().rect(r.shrink(1.0), 6.0, v.window_fill, Stroke::new(1.0, line), StrokeKind::Inside);
    ui.painter().with_clip_rect(r.shrink2(vec2(18.0, 0.0)).translate(vec2(-10.0, 0.0))).text(pos2(r.left() + 9.0, r.center().y), Align2::LEFT_CENTER, bidi::visual(text), FontId::proportional(12.5), v.text_color());
    ui.painter().text(pos2(r.right() - 11.0, r.center().y), Align2::CENTER_CENTER, ph::CARET_DOWN, FontId::proportional(10.0), v.weak_text_color());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, text));
    resp
}

fn font_menu(app: &mut App, ui: &mut Ui) {
    let id = ui.id().with("font-search");
    let mut q: String = ui.data_mut(|d| d.get_temp(id)).unwrap_or_default();
    let r = ui.add(TextEdit::singleline(&mut q).hint_text("Search fonts").desired_width(210.0));
    if ui.memory(|m| m.focused().is_none()) {
        r.request_focus();
    }
    let list: Vec<String> = app.fonts.families.iter().filter(|f| f.to_lowercase().contains(&q.to_lowercase())).cloned().collect();
    egui::ScrollArea::vertical().max_height(300.0).show_rows(ui, 25.0, list.len(), |ui, range| {
        ui.set_min_width(210.0);
        for f in &list[range] {
            if ui.add(Button::new(f).frame_when_inactive(false).min_size(vec2(206.0, 24.0))).clicked() {
                app.cmds.push(Cmd::Font(f.clone()));
                q.clear();
                ui.close();
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, q));
}

fn color_button(app: &mut App, ui: &mut Ui, icon: &str, tip: &str, path: &'static str, now: &str, none: &str) -> Option<String> {
    let theme = app.doc.m.get_theme();
    ui.spacing_mut().item_spacing.x = 0.0;
    let r = tool(ui, icon, tip, false);
    let c = ironcalc_base::types::Color::from_param(now).ok().map(|c| c.to_rgb(&theme)).and_then(|h| crate::grid::hex(&h));
    let y = r.rect.bottom() - 5.0;
    ui.painter().rect_filled(Rect::from_x_y_ranges(r.rect.x_range().shrink(6.0), y..=y + 3.0), 1.0, c.unwrap_or(Color32::TRANSPARENT));
    if r.clicked() {
        app.cmds.push(Cmd::Style(path, now.into()));
    }
    let d = tool_w(ui, ph::CARET_DOWN, &format!("{tip} choices"), false, 14.0);
    let mut out = None;
    drop(&d, true, |ui| {
        if let Some(c) = palette(ui, &theme, none, now) {
            app.cmds.push(Cmd::Style(path, c.clone()));
            if !c.is_empty() {
                out = Some(c);
            }
        }
    });
    ui.spacing_mut().item_spacing.x = 2.0;
    out
}

fn insert(app: &mut App, ui: &mut Ui) {
    for (i, l, t, c) in [
        (ph::ROWS_PLUS_TOP, "Row above", "Insert rows above the selection", Cmd::Insert { rows: true, after: false }),
        (ph::ROWS_PLUS_BOTTOM, "Row below", "Insert rows below the selection", Cmd::Insert { rows: true, after: true }),
        (ph::COLUMNS_PLUS_LEFT, "Column before", "Insert columns before the selection", Cmd::Insert { rows: false, after: false }),
        (ph::COLUMNS_PLUS_RIGHT, "Column after", "Insert columns after the selection", Cmd::Insert { rows: false, after: true }),
        (ph::FILE_PLUS, "Sheet", "Add a sheet", Cmd::NewSheet),
        (ph::LINK, "Link", "Link the cell to a web page or place (Ctrl+K)", Cmd::Dlg(Dialog::link())),
        (ph::FUNCTION, "Function", "Browse every function", Cmd::Dlg(Dialog::functions())),
        (ph::LIST_NUMBERS, "Numbering", "Number rows 1, 2, 3…", Cmd::NumberRows),
        (ph::STEPS, "Series", "Fill a series of numbers or dates", Cmd::Dlg(Dialog::series())),
    ] {
        let x = big(ui, i, l, t, false, false);
        go(app, x, c);
        if matches!(l, "Column after" | "Sheet" | "Link") {
            sep(ui);
        }
    }
}

fn formulas(app: &mut App, ui: &mut Ui) {
    let x = big(ui, ph::FUNCTION, "Function", "Browse every function", false, false);
    go(app, x, Cmd::Dlg(Dialog::functions()));
    sum_button(app, ui);
    sep(ui);
    for (icon, l, list) in [
        (ph::GIT_BRANCH, "Logic", &["IF", "IFS", "IFERROR", "AND", "OR", "NOT", "SWITCH"][..]),
        (ph::TEXT_AA, "Text", &["CONCAT", "TEXTJOIN", "LEFT", "RIGHT", "MID", "LEN", "TRIM", "UPPER", "LOWER", "SUBSTITUTE", "TEXT"][..]),
        (ph::CALENDAR_BLANK, "Date", &["TODAY", "NOW", "DATE", "YEAR", "MONTH", "DAY", "WEEKDAY", "EDATE", "EOMONTH", "NETWORKDAYS"][..]),
        (ph::BINOCULARS, "Lookup", &["XLOOKUP", "VLOOKUP", "HLOOKUP", "INDEX", "MATCH", "FILTER", "SORT", "UNIQUE", "CHOOSE", "OFFSET"][..]),
        (ph::CALCULATOR, "Math", &["SUM", "SUMIF", "SUMIFS", "SUMPRODUCT", "ROUND", "ROUNDUP", "ROUNDDOWN", "ABS", "MOD", "POWER", "SQRT"][..]),
        (ph::CHART_BAR, "Statistics", &["AVERAGE", "AVERAGEIF", "COUNT", "COUNTA", "COUNTIF", "COUNTIFS", "MAX", "MIN", "MEDIAN", "RANK", "STDEV.S"][..]),
        (ph::COINS, "Finance", &["PMT", "PV", "FV", "NPV", "IRR"][..]),
    ] {
        let x = big(ui, icon, l, &format!("{l} functions"), false, true);
        drop(&x, false, |ui| {
            for f in list {
                if item(ui, ph::FUNCTION, f, crate::edit::help(f).map_or("", |h| h.2)) {
                    app.cmds.push(Cmd::InsertFn(f.to_string()));
                }
            }
        });
    }
    sep(ui);
    let x = big(ui, ph::TAG, "Names", "Name cells and manage names", false, false);
    go(app, x, Cmd::Dlg(Dialog::names()));
    let x = big(ui, ph::ARROWS_CLOCKWISE, "Recalculate", "Recalculate everything (F9)", false, false);
    go(app, x, Cmd::Recalc);
}

fn data(app: &mut App, ui: &mut Ui) {
    let id = app.doc.ws(app.doc.sheet()).sheet_id;
    let on = app.doc.filters.get(&id).map(|f| !f.allowed.is_empty());
    for (i, l, t, c) in [
        (ph::SORT_ASCENDING, "A to Z", "Sort by the active column, smallest first", Cmd::Sort(true)),
        (ph::SORT_DESCENDING, "Z to A", "Sort by the active column, largest first", Cmd::Sort(false)),
        (ph::LIST_DASHES, "Sort by…", "Sort by several columns", Cmd::Dlg(Dialog::sort())),
    ] {
        let x = big(ui, i, l, t, false, false);
        go(app, x, c);
    }
    sep(ui);
    let x = big(ui, ph::FUNNEL, "Filter", "Show filter buttons on the table (Ctrl+Shift+L)", on.is_some(), false);
    go(app, x, Cmd::Filter);
    ui.add_enabled_ui(on == Some(true), |ui| {
        let x = big(ui, ph::FUNNEL_X, "Clear filter", "Show all rows again", false, false);
        go(app, x, Cmd::ClearFilters);
    });
    let x = big(ui, ph::ARROWS_CLOCKWISE, "Reapply", "Apply the filter again after changing data", false, false);
    if on == Some(true) {
        go(app, x, Cmd::ReapplyFilter);
    }
    sep(ui);
    for (i, l, t, c) in [
        (ph::SPLIT_HORIZONTAL, "Split text", "Split one column of text into several", Cmd::Dlg(Dialog::split())),
        (ph::COPY_SIMPLE, "Remove duplicates", "Keep only the first of each repeated row", Cmd::Dedupe),
        (ph::STEPS, "Series", "Fill a series of numbers or dates", Cmd::Dlg(Dialog::series())),
    ] {
        let x = big(ui, i, l, t, false, false);
        go(app, x, c);
    }
}

fn view(app: &mut App, ui: &mut Ui) {
    let s = app.doc.sheet();
    let ws = app.doc.ws(s);
    let (frozen, grid, rtl) = (ws.frozen_rows + ws.frozen_columns > 0, ws.show_grid_lines, app.doc.rtl.contains(&ws.sheet_id));
    let x = big(ui, ph::SNOWFLAKE, "Freeze", "Keep rows and columns in view", frozen, true);
    drop(&x, false, |ui| {
        for (i, t, c) in [
            (ph::TABLE, "Above and before the active cell", Cmd::FreezeAt),
            (ph::ROWS, "Top row", Cmd::FreezeRow),
            (ph::COLUMNS, "First column", Cmd::FreezeCol),
            (ph::X, "Unfreeze", Cmd::Unfreeze),
        ] {
            if item(ui, i, t, "") {
                app.cmds.push(c);
            }
        }
    });
    for (i, l, t, on, c) in [
        (ph::GRID_FOUR, "Gridlines", "Show or hide gridlines", grid, Cmd::Gridlines),
        (ph::PARAGRAPH, "Right to left", "Put column A on the right, for Arabic and Hebrew", rtl, Cmd::Rtl),
        (if app.settings.dark { ph::SUN } else { ph::MOON }, if app.settings.dark { "Light mode" } else { "Dark mode" }, "Switch between light and dark", false, Cmd::Dark),
    ] {
        let x = big(ui, i, l, t, on, false);
        go(app, x, c);
    }
    sep(ui);
    let z = app.zoom;
    for (i, l, t, c) in [
        (ph::MAGNIFYING_GLASS_MINUS, "Smaller", "Zoom out", Cmd::Zoom(z - 0.1)),
        (ph::NUMBER_CIRCLE_ONE, "100%", "Actual size", Cmd::Zoom(1.0)),
        (ph::MAGNIFYING_GLASS_PLUS, "Larger", "Zoom in", Cmd::Zoom(z + 0.1)),
    ] {
        let x = big(ui, i, l, t, false, false);
        go(app, x, c);
    }
}

// ------------------------------------------------------------------- bottom

pub fn bottom(app: &mut App, ui: &mut Ui) {
    let pal = app.pal();
    Panel::bottom("tabs").exact_size(34.0).show_separator_line(false).frame(Frame::new().fill(pal.chrome).inner_margin(Margin { left: 8, right: 12, top: 3, bottom: 4 })).show(ui, |ui| {
        ui.horizontal_centered(|ui| {
            if tool(ui, ph::PLUS, "New sheet", false).clicked() {
                app.cmds.push(Cmd::NewSheet);
            }
            let all = tool(ui, ph::LIST, "All sheets", false);
            drop(&all, false, |ui| {
                for i in 0..app.doc.sheet_count() {
                    let vis = app.doc.visible(i);
                    let name = app.doc.ws(i).name.clone();
                    if item(ui, if i == app.doc.sheet() { ph::CHECK } else if vis { " " } else { ph::EYE_SLASH }, &name, if vis { "" } else { "Hidden: show" }) {
                        app.cmds.push(if vis { Cmd::Sheet(i) } else { Cmd::ShowSheet(i) });
                    }
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                status(app, ui, &pal);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    egui::ScrollArea::horizontal().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            sheet_tabs(app, ui, &pal);
                        });
                    });
                });
            });
        });
    });
}

fn status(app: &mut App, ui: &mut Ui, pal: &Pal) {
    let small = |t: String| RichText::new(t).size(12.0).color(pal.weak);
    let z = app.zoom;
    if tool_w(ui, ph::PLUS, "Zoom in", false, 24.0).clicked() {
        app.cmds.push(Cmd::Zoom(z + 0.1));
    }
    if ui.add(Button::new(small(format!("{:.0}%", z * 100.0))).frame_when_inactive(false).min_size(vec2(44.0, 24.0))).on_hover_text("Back to 100%").clicked() {
        app.cmds.push(Cmd::Zoom(1.0));
    }
    if tool_w(ui, ph::MINUS, "Zoom out", false, 24.0).clicked() {
        app.cmds.push(Cmd::Zoom(z - 0.1));
    }
    let st = app.selection_stats();
    if st.count > 1 {
        ui.add_space(10.0);
        let f = |n: f64| {
            let t = crate::doc::show_number(n, if n.fract() == 0.0 { "#,##0" } else { "#,##0.00" }).text;
            t
        };
        let mut parts = vec![("Count", st.count.to_string())];
        if st.nums > 0 {
            parts = vec![("Sum", f(st.sum)), ("Average", f(st.sum / st.nums as f64)), ("Max", f(st.max)), ("Min", f(st.min)), ("Count", st.count.to_string())];
            if ui.ctx().content_rect().width() < 1150.0 {
                parts.retain(|p| p.0 != "Max" && p.0 != "Min");
            }
        }
        for (k, v) in parts.iter().rev() {
            if ui.add(egui::Label::new(RichText::new(v).size(12.0).family(semibold()).color(pal.text)).sense(Sense::click())).on_hover_text("Click to copy").clicked() {
                ui.ctx().copy_text(v.clone());
            }
            ui.label(small((*k).into()));
            ui.add_space(6.0);
        }
    }
}

fn sheet_tabs(app: &mut App, ui: &mut Ui, pal: &Pal) {
    let theme = app.doc.m.get_theme();
    let now = app.doc.sheet();
    let mut centers: Vec<(u32, f32)> = vec![];
    let mut dropped = None;
    for i in 0..app.doc.sheet_count() {
        if !app.doc.visible(i) {
            continue;
        }
        if app.renaming.as_ref().is_some_and(|r| r.0 == i) {
            let (_, mut name, fresh) = app.renaming.take().unwrap();
            let r = ui.add(TextEdit::singleline(&mut name).desired_width(110.0).char_limit(31));
            if fresh {
                r.request_focus();
                let mut st = TextEdit::load_state(ui.ctx(), r.id).unwrap_or_default();
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(name.chars().count()))));
                st.store(ui.ctx(), r.id);
            }
            if ui.input(|x| x.key_pressed(Key::Escape)) {
                continue;
            }
            if r.lost_focus() && !fresh {
                let x = app.doc.rename_sheet(i, name.trim());
                app.check(x);
            } else {
                app.renaming = Some((i, name, false));
            }
            continue;
        }
        let ws = app.doc.ws(i);
        let name = bidi::visual(&ws.name);
        let on = i == now;
        let color = crate::grid::hex(&ws.color.to_rgb(&theme)).filter(|_| ws.color.is_some());
        let f = FontId::new(12.5, if on { semibold() } else { egui::FontFamily::Proportional });
        let w = ui.painter().layout_no_wrap(name.clone(), f.clone(), pal.text).size().x;
        let (r, resp) = ui.allocate_exact_size(vec2(w + 26.0, 27.0), Sense::click_and_drag());
        centers.push((i, r.center().x));
        if on {
            ui.painter().rect(r, 7.0, pal.surface, Stroke::new(1.0, pal.line), StrokeKind::Inside);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 7.0, pal.line.gamma_multiply(0.6));
        }
        ui.painter().text(r.center(), Align2::CENTER_CENTER, &name, f, if on { pal.accent } else { pal.text });
        if let Some(c) = color {
            ui.painter().hline(r.x_range().shrink(9.0), r.bottom() - 3.0, Stroke::new(3.0, c));
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
        if resp.clicked() {
            app.cmds.push(Cmd::Sheet(i));
        }
        if resp.double_clicked() {
            app.cmds.push(Cmd::RenameSheet(i));
        }
        if resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if resp.drag_stopped() {
            dropped = resp.interact_pointer_pos().map(|p| (i, p.x));
        }
        resp.context_menu(|ui| {
            ui.set_min_width(200.0);
            let last = app.doc.sheet_count() - 1;
            for (icon, t, c) in [
                (ph::PENCIL_SIMPLE, "Rename", Cmd::RenameSheet(i)),
                (ph::COPY, "Duplicate", Cmd::CopySheet(i)),
                (ph::ARROW_LEFT, "Move left", Cmd::MoveSheet(i, i.saturating_sub(1))),
                (ph::ARROW_RIGHT, "Move right", Cmd::MoveSheet(i, (i + 1).min(last))),
                (ph::EYE_SLASH, "Hide", Cmd::HideSheet(i)),
                (ph::TRASH, "Delete", Cmd::DeleteSheet(i)),
            ] {
                if item(ui, icon, t, "") {
                    app.cmds.push(c);
                    ui.close();
                }
            }
            sub(ui, ph::PALETTE, "Tab colour", |ui| {
                if let Some(c) = palette(ui, &theme, "No colour", "") {
                    app.cmds.push(Cmd::ColorSheet(i, c));
                }
            });
            let hidden = app.hidden_sheets();
            if !hidden.is_empty() {
                sub(ui, ph::EYE, "Show hidden sheet", |ui| {
                    for (h, n) in hidden {
                        if item(ui, ph::FILE, &n, "") {
                            app.cmds.push(Cmd::ShowSheet(h));
                            ui.close();
                        }
                    }
                });
            }
        });
    }
    if let Some((i, x)) = dropped {
        // Land among the visible tabs, wherever hidden ones sit.
        let to = centers.iter().filter(|c| c.0 != i && c.1 < x).map(|c| c.0).next_back();
        let to = match to {
            Some(t) if t < i => t + 1,
            Some(t) => t,
            None => centers.first().map_or(0, |c| c.0.min(i)),
        };
        if to != i {
            app.cmds.push(Cmd::MoveSheet(i, to));
        }
    }
}

pub fn toast(app: &mut App, ctx: &Context) {
    let pal = app.pal();
    let Some(t) = &app.toast else { return };
    let left = t.until.saturating_duration_since(Instant::now());
    if left.is_zero() {
        app.toast = None;
        return;
    }
    ctx.request_repaint_after(left);
    egui::Area::new("toast".into()).order(egui::Order::Tooltip).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -52.0)).interactable(false).show(ctx, |ui| {
        Frame::new().fill(if pal.dark { Color32::from_rgb(0x33, 0x3D, 0x3B) } else { Color32::from_rgb(0x1F, 0x2B, 0x28) }).corner_radius(9.0).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (i, c) = if t.error { (ph::WARNING_CIRCLE, Color32::from_rgb(0xFF, 0xA8, 0x94)) } else { (ph::CHECK_CIRCLE, Color32::from_rgb(0x7F, 0xE0, 0xBC)) };
                ui.label(RichText::new(i).size(17.0).color(c));
                ui.scope(|ui| {
                    ui.set_max_width(ctx.content_rect().width().min(800.0) - 100.0);
                    ui.add(egui::Label::new(RichText::new(bidi::visual(&t.text)).color(Color32::WHITE)).wrap());
                });
            });
        });
    });
}
