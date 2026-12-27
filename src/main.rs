#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::ViewportBuilder;
use hajjaj_sheets::{app::App, doc::Doc};

fn main() -> eframe::Result {
    let arg = std::env::args().nth(1);
    if matches!(arg.as_deref(), Some("-h" | "--help")) {
        println!("Usage: hajjaj-sheets [FILE]\n       hajjaj-sheets --sample   open the sample workbook");
        return Ok(());
    }
    #[cfg(windows)]
    hajjaj_sheets::setup::started();
    #[cfg(target_os = "macos")]
    hajjaj_sheets::finder::listen();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../packaging/icons/256.png")).expect("the icon is a PNG");
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Hajjaj Sheets")
            .with_app_id("hajjaj-sheets")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([720.0, 460.0])
            .with_icon(icon),
        #[cfg(target_os = "macos")]
        renderer: if has_metal() { eframe::Renderer::Wgpu } else { eframe::Renderer::Glow },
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

/// wgpu draws only with Metal on a Mac, and most virtual machines have none. macOS can still run OpenGL in software there.
#[cfg(target_os = "macos")]
fn has_metal() -> bool {
    use objc2::{rc::Retained, runtime::NSObject};
    #[link(name = "Metal", kind = "framework")]
    unsafe extern "C" {
        fn MTLCreateSystemDefaultDevice() -> *mut NSObject;
    }
    unsafe { Retained::from_raw(MTLCreateSystemDefaultDevice()) }.is_some()
}
