//! Makes this app the one that opens spreadsheets, when the user asks for it.
//!
//! Being listed under "Open with" needs none of this: the Windows installer, the macOS app
//! bundle and the AppImage's desktop entry declare the file types themselves.

#[cfg(target_os = "linux")]
use std::path::{Path, PathBuf};

/// Whether this copy is one the system can start for a file.
pub fn available() -> bool {
    #[cfg(windows)]
    return crate::setup::installed();
    #[cfg(not(windows))]
    crate::update::target().is_some()
}

/// Returns what to tell the user.
pub fn make_default() -> Result<&'static str, String> {
    imp().map_err(|e| format!("Could not change the default app: {e}"))
}

#[cfg(windows)]
fn imp() -> Result<&'static str, String> {
    // Windows lets only the user change this, on its own settings page.
    crate::setup::open("ms-settings:defaultapps?registeredAppUser=Hajjaj%20Sheets")?;
    Ok("Choose Hajjaj Sheets for the file types you want")
}

#[cfg(target_os = "macos")]
fn imp() -> Result<&'static str, String> {
    use objc2_foundation::{NSBundle, NSString};
    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        // NSString and CFString are interchangeable.
        fn LSSetDefaultRoleHandlerForContentType(kind: &NSString, role: u32, app: &NSString) -> i32;
    }
    let app = NSBundle::mainBundle().bundleIdentifier().ok_or("the app has no identifier")?;
    for kind in [
        "org.openxmlformats.spreadsheetml.sheet",
        "org.openxmlformats.spreadsheetml.sheet.macroenabled",
        "com.microsoft.excel.xls",
        "com.microsoft.excel.sheet.binary.macroenabled",
        "org.oasis-open.opendocument.spreadsheet",
        "public.comma-separated-values-text",
        "public.tab-separated-values-text",
    ] {
        let e = unsafe { LSSetDefaultRoleHandlerForContentType(&NSString::from_str(kind), u32::MAX, &app) };
        if e != 0 {
            return Err(format!("macOS error {e}"));
        }
    }
    Ok(DONE)
}

#[cfg(target_os = "linux")]
fn imp() -> Result<&'static str, String> {
    let program = std::env::var_os("APPIMAGE").ok_or("this copy is not an AppImage")?;
    let entry = desktop_entry(Path::new(&program), &dirs::data_dir().ok_or("there is no data folder")?)
        .map_err(|e| e.to_string())?;
    let r = std::process::Command::new("xdg-mime").arg("default").arg(entry).args(types()).status();
    match r {
        Ok(s) if s.success() => Ok(DONE),
        Ok(s) => Err(format!("xdg-mime stopped with {s}")),
        Err(e) => Err(format!("xdg-mime: {e}")),
    }
}

#[cfg(not(windows))]
const DONE: &str = "Excel and CSV files now open with Hajjaj Sheets";

#[cfg(target_os = "linux")]
const ENTRY: &str = include_str!("../packaging/hajjaj-sheets.desktop");

#[cfg(target_os = "linux")]
fn types() -> impl Iterator<Item = &'static str> {
    ENTRY.lines().find_map(|l| l.strip_prefix("MimeType=")).unwrap_or_default().split(';').filter(|t| !t.is_empty())
}

/// The name of the desktop entry that starts `program`: one that a tool such as
/// AppImageLauncher made, or else our own, which this writes along with its icon.
#[cfg(target_os = "linux")]
fn desktop_entry(program: &Path, data: &Path) -> std::io::Result<PathBuf> {
    let p = program.to_string_lossy();
    let apps = data.join("applications");
    let ours = "hajjaj-sheets.desktop";
    for f in std::fs::read_dir(&apps).into_iter().flatten().flatten() {
        let name = PathBuf::from(f.file_name());
        let made = name.extension().is_some_and(|e| e == "desktop") && name != Path::new(ours);
        if made
            && std::fs::read_to_string(f.path())
                .is_ok_and(|t| t.lines().any(|l| l.strip_prefix("TryExec=").is_some_and(|x| x == p)))
        {
            return Ok(name);
        }
    }
    let mut quoted = String::new();
    for c in p.chars() {
        match c {
            // Escaped once for the quotes and once more for the file format.
            '"' | '`' | '$' => quoted.extend(['\\', '\\', c]),
            '\\' => quoted.push_str(r"\\\\"),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    std::fs::create_dir_all(&apps)?;
    std::fs::write(apps.join(ours), ENTRY.replace("Exec=hajjaj-sheets", &format!("Exec=\"{quoted}\"")))?;
    let icons = data.join("icons/hicolor/256x256/apps");
    std::fs::create_dir_all(&icons)?;
    std::fs::write(icons.join("hajjaj-sheets.png"), include_bytes!("../packaging/icons/256.png"))?;
    // Only a cache, which some desktops refresh by themselves.
    let _ = std::process::Command::new("update-desktop-database").arg(&apps).status();
    Ok(ours.into())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn the_desktop_entry_is_found_or_written() {
        let d = std::env::temp_dir().join(format!("hajjaj-register-{}", std::process::id()));
        let app = Path::new("/My apps/100% $heets.AppImage");
        assert_eq!(desktop_entry(app, &d).unwrap(), Path::new("hajjaj-sheets.desktop"));
        let t = std::fs::read_to_string(d.join("applications/hajjaj-sheets.desktop")).unwrap();
        assert!(t.contains(r#"Exec="/My apps/100%% \\$heets.AppImage" %f"#), "{t}");
        assert!(d.join("icons/hicolor/256x256/apps/hajjaj-sheets.png").is_file());
        std::fs::write(d.join("applications/tool-1.desktop"), format!("TryExec={}\n", app.display())).unwrap();
        assert_eq!(desktop_entry(app, &d).unwrap(), Path::new("tool-1.desktop"));
        std::fs::remove_dir_all(&d).unwrap();
        assert!(types().any(|t| t == "text/csv") && types().count() == 7);
    }
}
