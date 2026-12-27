#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::{IconData, ViewportBuilder};
use hajjaj_sheets::{app::App, doc::Doc};

fn icon() -> IconData {
    let n = 64usize;
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = ((x as f32 - 31.5).abs() - 17.5, (y as f32 - 31.5).abs() - 17.5);
            let d = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
            let a = (14.5 - d).clamp(0.0, 1.0);
            let (cx, cy) = ((x as i32 - 14) / 12, (y as i32 - 14) / 12);
            let inside = (14..50).contains(&x) && (14..50).contains(&y) && (x - 14) % 12 < 10 && (y - 14) % 12 < 10;
            let h = inside && (cx != 1 || cy == 1);
            let c = if h { [255, 255, 255] } else { [0x0E, 0x7A, 0x5A] };
            rgba[(y * n + x) * 4..][..4].copy_from_slice(&[c[0], c[1], c[2], (a * 255.0) as u8]);
        }
    }
    IconData { rgba, width: n as u32, height: n as u32 }
}

fn main() -> eframe::Result {
    let arg = std::env::args().nth(1);
    if matches!(arg.as_deref(), Some("-h" | "--help")) {
        println!("Usage: hajjaj-sheets [FILE]\n       hajjaj-sheets --sample   open the sample workbook");
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Hajjaj Sheets")
            .with_app_id("hajjaj-sheets")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([720.0, 460.0])
            .with_icon(icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Hajjaj Sheets",
        options,
        Box::new(move |cc| {
            let settings = dirs::config_dir().map(|d| d.join("hajjaj-sheets").join("settings.json"));
            let sample = arg.as_deref() == Some("--sample");
            let mut app = App::new(&cc.egui_ctx, if sample { Doc::sample() } else { Doc::blank() }, settings);
            if let (Some(p), false) = (arg, sample) {
                let p = std::path::PathBuf::from(p);
                app.load(&cc.egui_ctx, std::path::absolute(&p).unwrap_or(p));
            }
            app.auto_update(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}
