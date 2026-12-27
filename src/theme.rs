//! Colours, spacing and fonts.

use std::collections::HashMap;
use std::sync::{mpsc, Arc};

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke,
    TextStyle, Theme, Visuals,
};

#[derive(Clone, Copy)]
pub struct Pal {
    pub dark: bool,
    pub chrome: Color32,  // window background, title row
    pub surface: Color32, // ribbon, menus
    pub line: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub hover: Color32,
    pub cell: Color32,
    pub grid: Color32,
    pub header: Color32,
    pub danger: Color32,
}

const fn c(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

impl Pal {
    pub fn get(dark: bool) -> Pal {
        if dark {
            Pal {
                dark,
                chrome: c(0x161B1A),
                surface: c(0x1F2625),
                line: c(0x323B39),
                text: c(0xE4EAE8),
                weak: c(0x93A09D),
                accent: c(0x3FBF95),
                accent_soft: c(0x22443A),
                hover: c(0x2B3432),
                cell: c(0x191F1E),
                grid: c(0x2C3533),
                header: c(0x1F2625),
                danger: c(0xF0806E),
            }
        } else {
            Pal {
                dark,
                chrome: c(0xEEF2F0),
                surface: c(0xFFFFFF),
                line: c(0xD9E0DD),
                text: c(0x1C2624),
                weak: c(0x64726E),
                accent: c(0x0E7A5A),
                accent_soft: c(0xD5EBE2),
                hover: c(0xEDF2F0),
                cell: c(0xFFFFFF),
                grid: c(0xE1E6E4),
                header: c(0xF6F8F7),
                danger: c(0xC03A2B),
            }
        }
    }
}

pub fn apply(ctx: &Context, dark: bool) {
    let p = Pal::get(dark);
    ctx.set_theme(if dark { Theme::Dark } else { Theme::Light });
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.chrome;
    v.window_fill = p.surface;
    v.extreme_bg_color = if dark { p.chrome } else { p.surface };
    v.faint_bg_color = p.hover;
    v.override_text_color = None;
    v.window_stroke = Stroke::new(1.0, p.line);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_shadow = egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if dark { 110 } else { 38 }) };
    v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(if dark { 100 } else { 30 }) };
    v.selection.bg_fill = p.accent.gamma_multiply(if dark { 0.45 } else { 0.25 });
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.hyperlink_color = p.accent;
    v.weak_text_color = Some(p.weak);
    let r = CornerRadius::same(6);
    for (w, bg, line) in [
        (&mut v.widgets.noninteractive, p.surface, p.line),
        (&mut v.widgets.inactive, p.hover, p.line.lerp_to_gamma(p.weak, 0.3)),
        (&mut v.widgets.hovered, p.hover, p.accent),
        (&mut v.widgets.active, p.accent_soft, p.accent),
        (&mut v.widgets.open, p.accent_soft, p.line),
    ] {
        w.bg_fill = bg;
        w.weak_bg_fill = bg;
        w.bg_stroke = Stroke::new(1.0, line);
        w.fg_stroke = Stroke::new(1.0, p.text);
        w.corner_radius = r;
        w.expansion = 0.0;
    }
    // Both slots: whichever theme egui thinks is active, it looks the way we chose.
    ctx.set_visuals_of(Theme::Dark, v.clone());
    ctx.set_visuals_of(Theme::Light, v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(6.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.window_margin = egui::Margin::same(18);
        s.interaction.tooltip_delay = 0.4;
        s.interaction.selectable_labels = false;
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(11.0)),
            (TextStyle::Body, FontId::proportional(13.0)),
            (TextStyle::Button, FontId::proportional(13.0)),
            (TextStyle::Heading, FontId::new(16.0, semibold())),
            (TextStyle::Monospace, FontId::monospace(12.5)),
        ]
        .into();
    });
}

pub fn semibold() -> FontFamily {
    FontFamily::Name("ui-semibold".into())
}

type Key = (String, bool, bool);

/// Loads the fonts a workbook asks for, on demand, from the system.
pub struct FontBook {
    defs: FontDefinitions,
    db: Option<fontdb::Database>,
    rx: Option<mpsc::Receiver<fontdb::Database>>,
    ready: HashMap<Key, FontFamily>,
    pending: HashMap<Key, u64>,
    pub families: Vec<String>,
    cjk: bool,
}

const FACES: [(&str, &[u8]); 4] = [
    ("carlito", include_bytes!("../assets/fonts/Carlito-Regular.ttf")),
    ("carlito-b", include_bytes!("../assets/fonts/Carlito-Bold.ttf")),
    ("carlito-i", include_bytes!("../assets/fonts/Carlito-Italic.ttf")),
    ("carlito-bi", include_bytes!("../assets/fonts/Carlito-BoldItalic.ttf")),
];

fn suffix(b: bool, i: bool) -> &'static str {
    match (b, i) {
        (false, false) => "",
        (true, false) => "-b",
        (false, true) => "-i",
        (true, true) => "-bi",
    }
}

/// Metric-compatible stand-ins for Microsoft's fonts.
fn alias(name: &str) -> &'static [&'static str] {
    match name.to_lowercase().as_str() {
        "arial" | "helvetica" => &["Liberation Sans", "Arimo"],
        "arial narrow" => &["Liberation Sans Narrow"],
        "times new roman" | "times" => &["Liberation Serif", "Tinos"],
        "courier new" | "consolas" => &["Liberation Mono", "Cousine"],
        "cambria" => &["Caladea"],
        "georgia" => &["Gelasio"],
        "segoe ui" => &["Inter", "Open Sans"],
        "tahoma" | "verdana" => &["DejaVu Sans"],
        "simplified arabic" | "traditional arabic" | "sakkal majalla" => &["Amiri", "Noto Naskh Arabic"],
        _ => &[],
    }
}

/// Ascent, descent and line gap in ems, as egui reads them.
fn metrics(f: &FontData) -> Option<(f32, f32, f32)> {
    let d: &[u8] = &f.font;
    let u16at = |o: usize| Some(u16::from_be_bytes(d.get(o..o + 2)?.try_into().ok()?));
    let i16at = |o: usize| u16at(o).map(|v| v as i16 as f32);
    let u32at = |o: usize| Some(u32::from_be_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize);
    let base = if d.starts_with(b"ttcf") { u32at(12 + 4 * f.index as usize)? } else { 0 };
    let table = |tag: &[u8]| {
        (0..u16at(base + 4)? as usize).map(|i| base + 12 + 16 * i).find(|o| d.get(*o..o + 4) == Some(tag)).and_then(|o| u32at(o + 8))
    };
    let em = u16at(table(b"head")? + 18)? as f32;
    let h = table(b"hhea")?;
    let os2 = table(b"OS/2");
    let at = match os2 {
        Some(o) if u16at(o + 62)? & 0x80 != 0 || i16at(h + 4)? == 0.0 && i16at(h + 6)? == 0.0 => o + 68,
        _ => h + 4,
    };
    Some((i16at(at)? / em, i16at(at + 2)? / em, i16at(at + 4)? / em))
}

/// Registers a copy of `font` whose baseline meets that of `primary` when both appear in
/// one line. (egui centres mixed fonts instead, so Arabic and Latin would not line up.)
fn adapt(defs: &mut FontDefinitions, font: &str, primary: &str) -> String {
    let id = format!("{font}@{primary}");
    let (Some(f), Some(p)) = (defs.font_data.get(font), defs.font_data.get(primary)) else { return font.into() };
    let mut out = FontData::clone(f);
    if let (Some((a, d, g)), Some((pa, pd, pg))) = (metrics(f), metrics(p)) {
        out.tweak.y_offset_factor = pa + p.tweak.y_offset_factor - a - 0.5 * ((pa - pd + pg) - (a - d + g));
    }
    defs.font_data.insert(id.clone(), Arc::new(out));
    id
}

/// The faces tried in turn for a cell font: itself, then ones that fill its gaps.
fn chain(defs: &mut FontDefinitions, face: &str, bold: bool) -> Vec<String> {
    if let Some(f) = defs.font_data.get(face) {
        // Office puts a font's line gap above the text; egui puts it below.
        let gap = metrics(f).map_or(0.0, |m| m.2);
        let mut f = FontData::clone(f);
        f.tweak.y_offset_factor = gap * 0.9;
        defs.font_data.insert(face.into(), Arc::new(f));
    }
    let mut v = vec![face.to_string()];
    for f in [if bold { "arabic-b" } else { "arabic" }, "inter", "fallback", "cjk"] {
        if defs.font_data.contains_key(f) {
            v.push(adapt(defs, f, face));
        }
    }
    v.push("phosphor".into());
    v
}

impl FontBook {
    pub fn new(ctx: &Context) -> FontBook {
        let mut defs = FontDefinitions::empty();
        let mut add = |n: &str, b: &'static [u8]| {
            defs.font_data.insert(n.into(), Arc::new(FontData::from_static(b)));
        };
        for (n, b) in FACES {
            add(n, b);
        }
        add("inter", include_bytes!("../assets/fonts/Inter-Regular.ttf"));
        add("inter-sb", include_bytes!("../assets/fonts/Inter-SemiBold.ttf"));
        let arabic: &'static [u8] = include_bytes!("../assets/fonts/NotoSansArabic.ttf");
        add("arabic", arabic);
        let mut bold = FontData::from_static(arabic);
        bold.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", 700.0)]);
        defs.font_data.insert("arabic-b".into(), Arc::new(bold));
        defs.font_data.insert("phosphor".into(), Arc::new(egui_phosphor::Variant::Regular.font_data()));
        let fam = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (ar, arb) = (adapt(&mut defs, "arabic", "inter"), adapt(&mut defs, "arabic-b", "inter-sb"));
        defs.families.insert(FontFamily::Proportional, fam(&["inter", "phosphor", &ar]));
        defs.families.insert(FontFamily::Monospace, fam(&["inter", "phosphor", &ar]));
        defs.families.insert(semibold(), fam(&["inter-sb", "phosphor", &arb]));
        let mut ready = HashMap::new();
        for (b, i) in [(false, false), (true, false), (false, true), (true, true)] {
            let f = FontFamily::Name(format!("calibri{}", suffix(b, i)).into());
            let chain = chain(&mut defs, &format!("carlito{}", suffix(b, i)), b);
            defs.families.insert(f.clone(), chain);
            ready.insert(("calibri".to_string(), b, i), f);
        }
        ctx.set_fonts(defs.clone());
        let (tx, rx) = mpsc::channel();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let mut db = fontdb::Database::new();
            db.load_system_fonts();
            let _ = tx.send(db);
            c.request_repaint();
        });
        FontBook {
            defs,
            db: None,
            rx: Some(rx),
            ready,
            pending: HashMap::new(),
            families: vec!["Calibri".into()],
            cjk: false,
        }
    }

    /// Call once per frame. Returns true when text laid out earlier should be redone.
    pub fn poll(&mut self, ctx: &Context) -> bool {
        if let Some(db) = self.rx.as_ref().and_then(|r| r.try_recv().ok()) {
            self.rx = None;
            let mut names: Vec<String> = db
                .faces()
                .filter_map(|f| f.families.first().map(|n| n.0.clone()))
                .filter(|n| !n.starts_with('.') && !n.contains("Emoji"))
                .collect();
            names.extend(["Calibri", "Arial", "Times New Roman", "Courier New", "Cambria"].map(String::from));
            names.sort_by_key(|n| n.to_lowercase());
            names.dedup();
            self.families = names;
            self.db = Some(db);
            // A broad fallback for scripts the bundled fonts lack.
            if let Some(d) = self.load(&["DejaVu Sans", "Segoe UI", "Arial Unicode MS"], false, false) {
                self.add_fallback(ctx, "fallback", d);
            }
            return true;
        }
        let now = ctx.cumulative_pass_nr();
        let done: Vec<Key> = self.pending.iter().filter(|(_, n)| now > **n).map(|(k, _)| k.clone()).collect();
        for k in &done {
            self.pending.remove(k);
            let f = FontFamily::Name(format!("{}{}", k.0, suffix(k.1, k.2)).into());
            self.ready.insert(k.clone(), f);
        }
        !done.is_empty()
    }

    fn load(&self, names: &[&str], b: bool, i: bool) -> Option<Arc<FontData>> {
        let db = self.db.as_ref()?;
        names.iter().find_map(|n| {
            let id = db.query(&fontdb::Query {
                families: &[fontdb::Family::Name(n)],
                weight: if b { fontdb::Weight::BOLD } else { fontdb::Weight::NORMAL },
                style: if i { fontdb::Style::Italic } else { fontdb::Style::Normal },
                ..Default::default()
            })?;
            db.with_face_data(id, |d, index| {
                // Kept for the life of the program, so every family can share the bytes.
                let mut f = FontData::from_static(Vec::leak(d.to_vec()));
                f.index = index;
                Arc::new(f)
            })
        })
    }

    pub fn family(&mut self, ctx: &Context, name: &str, b: bool, i: bool) -> FontFamily {
        let key = (name.to_lowercase(), b, i);
        if let Some(f) = self.ready.get(&key) {
            return f.clone();
        }
        let fallback = FontFamily::Name(format!("calibri{}", suffix(b, i)).into());
        if self.db.is_none() || self.pending.contains_key(&key) {
            return fallback; // for now; poll() reports when to redo
        }
        let mut names = vec![name];
        names.extend(alias(name));
        let Some(data) = self.load(&names, b, i) else {
            self.ready.insert(key, fallback.clone());
            return fallback;
        };
        let id = format!("{}{}", key.0, suffix(b, i));
        self.defs.font_data.insert(id.clone(), data);
        let chain = chain(&mut self.defs, &id, b);
        self.defs.families.insert(FontFamily::Name(id.into()), chain);
        ctx.set_fonts(self.defs.clone());
        self.pending.insert(key, ctx.cumulative_pass_nr());
        ctx.request_repaint();
        fallback
    }

    /// CJK fonts are tens of megabytes, so they load only when a cell needs one.
    pub fn want(&mut self, ctx: &Context, text: &str) {
        if self.cjk || self.db.is_none() || text.is_ascii() || !text.chars().any(|c| matches!(c as u32, 0x3000..=0x9FFF | 0xAC00..=0xD7AF | 0xFF00..=0xFFEF)) {
            return;
        }
        self.cjk = true;
        let names = ["Noto Sans CJK SC", "Noto Sans CJK JP", "Noto Sans SC", "Microsoft YaHei", "PingFang SC", "Droid Sans Fallback"];
        if let Some(d) = self.load(&names, false, false) {
            self.add_fallback(ctx, "cjk", d);
        }
    }

    fn add_fallback(&mut self, ctx: &Context, id: &str, d: Arc<FontData>) {
        self.defs.font_data.insert(id.into(), d);
        let firsts: Vec<_> = self.defs.families.iter().map(|(k, v)| (k.clone(), v[0].clone())).collect();
        for (k, first) in firsts {
            let a = adapt(&mut self.defs, id, &first);
            self.defs.families.get_mut(&k).unwrap().push(a);
        }
        ctx.set_fonts(self.defs.clone());
    }
}
