//! Updates from this project's GitHub releases.
//!
//! Only copies built for release update themselves: the AppImage, the Windows program and
//! the macOS app. A copy built from source never does. The download must match the SHA-256
//! that GitHub publishes for it, and is swapped in whole, so a failed update changes nothing.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use semver::Version;
use sha2::{Digest, Sha256};

const REPO: &str = "mohamedhagag/hajjaj-sheets";
const LIMIT: u64 = 300 << 20;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The file (or macOS app folder) to replace.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    path: PathBuf,
    asset: &'static str,
}

#[derive(Debug, PartialEq)]
pub enum Status {
    Current,
    Installed(String),
    Failed(String),
}

pub fn target() -> Option<Target> {
    // Set by the release workflow.
    option_env!("HAJJAJ_RELEASE")?;
    let exe = std::env::current_exe().ok()?;
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        appimage(&exe, std::env::var_os("APPDIR")?.as_ref(), std::env::var_os("APPIMAGE")?.into())
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        Some(Target { path: exe, asset: "Hajjaj-Sheets-windows-x86_64.exe" })
    } else if cfg!(target_os = "macos") {
        // …/Hajjaj Sheets.app/Contents/MacOS/hajjaj-sheets
        let app = exe.ancestors().nth(3)?;
        (app.extension()? == "app").then(|| Target { path: app.into(), asset: "Hajjaj-Sheets-macos-universal.zip" })
    } else {
        None
    }
}

/// The variables may be inherited from another AppImage that started us, whose file we must
/// not touch: ours is the one whose mount we run from.
fn appimage(exe: &Path, dir: &Path, file: PathBuf) -> Option<Target> {
    exe.starts_with(dir).then_some(Target { path: file, asset: "Hajjaj-Sheets-x86_64.AppImage" })
}

pub fn start(target: Target, wake: impl Fn() + Send + 'static) -> mpsc::Receiver<Status> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let s = run(&target).unwrap_or_else(Status::Failed);
        let _ = tx.send(s);
        wake();
    });
    rx
}

#[derive(Debug, PartialEq)]
struct Release {
    version: Version,
    url: String,
    sha256: String,
}

/// Reads GitHub's answer. None when there is nothing newer.
fn newer(json: &str, asset: &str, current: &Version) -> Result<Option<Release>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().unwrap_or_default();
    let version = Version::parse(tag.trim_start_matches('v')).map_err(|_| "the release has no version".to_string())?;
    if version <= *current {
        return Ok(None);
    }
    let a = v["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|a| a["name"] == asset))
        .ok_or("the release has no download for this system")?;
    let url = a["browser_download_url"].as_str().unwrap_or_default().to_string();
    let sha256 = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).unwrap_or_default().to_lowercase();
    if !url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) || sha256.len() != 64 {
        return Err("the release can't be verified".into());
    }
    Ok(Some(Release { version, url, sha256 }))
}

fn get(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .user_agent("hajjaj-sheets")
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(900)))
        .build()
        .into();
    let mut r = agent.get(url).call().map_err(|e| e.to_string())?;
    let mut v = Vec::new();
    r.body_mut().as_reader().take(limit).read_to_end(&mut v).map_err(|e| e.to_string())?;
    Ok(v)
}

fn run(t: &Target) -> Result<Status, String> {
    let json = get(&format!("https://api.github.com/repos/{REPO}/releases/latest"), 4 << 20)?;
    let json = String::from_utf8(json).map_err(|e| e.to_string())?;
    let Some(r) = newer(&json, t.asset, &Version::parse(VERSION).unwrap())? else { return Ok(Status::Current) };
    let data = get(&r.url, LIMIT)?;
    let sum: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
    if sum != r.sha256 {
        return Err("the download is damaged".into());
    }
    let name = t.path.file_name().unwrap_or_default().to_string_lossy();
    let tmp = t.path.with_file_name(format!(".{name}.{}.new", std::process::id()));
    let done = write(&tmp, &data).and_then(|()| install(&tmp, &t.path));
    if tmp.is_dir() {
        let _ = std::fs::remove_dir_all(&tmp);
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
    done.map_err(|e| format!("the app could not be replaced ({e})"))?;
    Ok(Status::Installed(r.version.to_string()))
}

fn write(tmp: &Path, data: &[u8]) -> std::io::Result<()> {
    std::fs::write(tmp, data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(tmp, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

#[cfg(windows)]
fn install(tmp: &Path, _: &Path) -> std::io::Result<()> {
    // Windows can't overwrite a running program; this moves it aside first.
    self_replace::self_replace(tmp)
}

#[cfg(target_os = "macos")]
fn install(zip: &Path, app: &Path) -> std::io::Result<()> {
    let dir = zip.with_extension("folder");
    let old = zip.with_extension("old");
    let r = (|| {
        std::fs::create_dir(&dir)?;
        let ok = std::process::Command::new("/usr/bin/ditto").args(["-x", "-k"]).arg(zip).arg(&dir).status()?.success();
        let new = dir.join("Hajjaj Sheets.app");
        if !ok || !new.join("Contents/MacOS/hajjaj-sheets").is_file() {
            return Err(std::io::Error::other("the download is incomplete"));
        }
        std::fs::rename(app, &old)?;
        std::fs::rename(&new, app).inspect_err(|_| {
            let _ = std::fs::rename(&old, app);
        })?;
        let _ = std::fs::remove_dir_all(&old);
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&dir);
    r
}

#[cfg(not(any(windows, target_os = "macos")))]
fn install(tmp: &Path, file: &Path) -> std::io::Result<()> {
    std::fs::rename(tmp, file)
}

/// Starts the new version, with the workbook that was open.
pub fn relaunch(t: &Target, doc: Option<&Path>) -> std::io::Result<()> {
    let mut c = if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("/usr/bin/open");
        c.arg("-n").arg(&t.path);
        if doc.is_some() {
            c.arg("--args");
        }
        c
    } else {
        std::process::Command::new(&t.path)
    };
    c.args(doc).spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(tag: &str, url: &str, digest: &str) -> String {
        format!(r#"{{"tag_name":"{tag}","assets":[{{"name":"a","browser_download_url":"{url}","digest":"{digest}"}}]}}"#)
    }

    #[test]
    fn only_newer_verifiable_releases_count() {
        let url = format!("https://github.com/{REPO}/releases/download/v0.10.0/a");
        let sum = format!("sha256:{}", "AB".repeat(32));
        let now = Version::new(0, 9, 0);
        let r = newer(&json("v0.10.0", &url, &sum), "a", &now).unwrap().unwrap();
        assert_eq!((r.version, r.sha256), (Version::new(0, 10, 0), "ab".repeat(32)));
        assert_eq!(newer(&json("v0.9.0", &url, &sum), "a", &now), Ok(None));
        assert_eq!(newer(&json("v0.1.0", &url, &sum), "a", &now), Ok(None));
        assert!(newer(&json("v0.10.0", &url, ""), "a", &now).is_err());
        assert!(newer(&json("v0.10.0", "https://example.com/a", &sum), "a", &now).is_err());
        assert!(newer(&json("v0.10.0", &url, &sum), "b", &now).is_err());
        assert!(newer("{}", "a", &now).is_err());
    }

    #[test]
    fn another_programs_appimage_is_left_alone() {
        let f = PathBuf::from("/apps/x.AppImage");
        assert!(appimage(Path::new("/tmp/.mount_x/usr/bin/hajjaj-sheets"), Path::new("/tmp/.mount_x"), f.clone()).is_some());
        assert!(appimage(Path::new("/usr/bin/hajjaj-sheets"), Path::new("/tmp/.mount_x"), f).is_none());
    }

    #[test]
    fn source_builds_never_update() {
        if option_env!("HAJJAJ_RELEASE").is_none() {
            assert_eq!(target(), None);
        }
    }
}
