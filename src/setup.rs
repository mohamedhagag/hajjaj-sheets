//! What the Windows installer (`packaging/setup.iss`) needs from the running app.

use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegGetValueW, RegSetKeyValueW};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\HajjajSheets_is1";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn started() {
    // Lets the installer and uninstaller see that the app is running. Windows closes it on exit.
    unsafe { CreateMutexW(null(), 0, wide("HajjajSheetsRunning").as_ptr()) };
    show_version();
}

/// An update replaces only the program, so Windows' list of installed apps would keep showing
/// the version that was first installed.
fn show_version() {
    if installed() && read("DisplayVersion").as_deref() != Some(crate::update::VERSION) {
        let v = wide(crate::update::VERSION);
        let (key, name) = (wide(UNINSTALL), wide("DisplayVersion"));
        unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, v.as_ptr().cast(), v.len() as u32 * 2)
        };
    }
}

/// Whether this is the copy that the installer put in place.
pub fn installed() -> bool {
    let Some(dir) = read("InstallLocation") else { return false };
    let here = std::env::current_exe().and_then(|e| e.canonicalize()).ok();
    Path::new(&dir).canonicalize().is_ok_and(|d| here.as_deref().and_then(Path::parent) == Some(&d))
}

/// Opens a page of the Settings app.
pub fn open(page: &str) -> Result<(), String> {
    let r = unsafe { ShellExecuteW(null_mut(), null(), wide(page).as_ptr(), null(), null(), SW_SHOWNORMAL) };
    if r as usize > 32 { Ok(()) } else { Err(format!("Windows error {}", r as usize)) }
}

fn read(name: &str) -> Option<String> {
    let (key, name) = (wide(UNINSTALL), wide(name));
    let mut buf = vec![0u16; 1024];
    let mut bytes = buf.len() as u32 * 2;
    let r = unsafe {
        let out = buf.as_mut_ptr().cast();
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), out, &mut bytes)
    };
    (r == 0).then(|| String::from_utf16_lossy(&buf[..bytes as usize / 2]).trim_end_matches('\0').to_string())
}
