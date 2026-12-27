//! Updates from GitHub releases.
//!
//! The installer is downloaded over HTTPS and must match the SHA-256 that
//! GitHub reports for it. It then closes typev, replaces it and starts it again.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

use crate::language::Language;
use crate::log;

/// `owner/name`. GitHub Actions sets this, so only builds made there update.
const REPO: Option<&str> = option_env!("GITHUB_REPOSITORY");
const INSTALLER: &str = "typev-setup.exe";
const MAX_SIZE: u64 = 100 * 1024 * 1024;
const IDLE_MS: u32 = 60_000;

pub const FIRST_CHECK: Duration = Duration::from_secs(60);
pub const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u32, u32, u32);

impl Version {
    /// Reads `1.2.3` or `v1.2.3`. Pre-releases are not accepted.
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.strip_prefix('v').unwrap_or(text).split('.').map(str::parse);
        let version = Self(parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?);
        parts.next().is_none().then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    url: String,
    sha256: String,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

/// Translates the errors made here. Those from Windows and the network stay as
/// they are.
pub fn explain(error: &str, language: Language) -> &str {
    let vietnamese = match error {
        "the release has no usable version" => "bản phát hành không có số phiên bản hợp lệ",
        "the release has no installer" => "bản phát hành không có bộ cài",
        "the installer has no checksum" => "bộ cài không có mã kiểm tra",
        "the installer is not on the project's page" => "bộ cài không nằm trên trang của dự án",
        "the download is damaged" => "tệp tải về bị hỏng",
        _ => error,
    };
    language.tr(error, vietnamese)
}

fn read_release(json: &[u8], repo: &str) -> Result<Release, String> {
    let api: ApiRelease =
        serde_json::from_slice(json).map_err(|e| format!("unexpected answer from GitHub ({e})"))?;
    let version = Version::parse(&api.tag_name).ok_or("the release has no usable version")?;
    let asset = api
        .assets
        .into_iter()
        .find(|a| a.name == INSTALLER)
        .ok_or("the release has no installer")?;
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .ok_or("the installer has no checksum")?
        .to_lowercase();
    if !asset.browser_download_url.starts_with(&format!("https://github.com/{repo}/releases/")) {
        return Err("the installer is not on the project's page".to_owned());
    }
    Ok(Release { version, url: asset.browser_download_url, sha256 })
}

fn get(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(300)))
        .user_agent("typev")
        .tls_config(tls)
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|e| e.to_string())?;
    response.body_mut().with_config().limit(limit).read_to_vec().map_err(|e| e.to_string())
}

fn latest(repo: &str) -> Result<Release, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    read_release(&get(&url, 1024 * 1024)?, repo)
}

/// The latest release, if it is newer than this program.
pub fn check() -> Result<Option<Release>, String> {
    let repo = REPO.ok_or("this copy was not built by GitHub")?;
    let current = Version::parse(env!("CARGO_PKG_VERSION")).ok_or("bad own version")?;
    Ok(Some(latest(repo)?).filter(|r| r.version > current))
}

fn verify(bytes: &[u8], sha256: &str) -> Result<(), String> {
    let actual: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    if actual == sha256 { Ok(()) } else { Err("the download is damaged".to_owned()) }
}

/// Downloads and verifies the installer, and returns where it was saved.
pub fn download(release: &Release) -> Result<PathBuf, String> {
    let bytes = get(&release.url, MAX_SIZE)?;
    verify(&bytes, &release.sha256)?;
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("no LOCALAPPDATA folder")?)
        .join("typev-update");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(INSTALLER);
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn install(installer: &Path) -> Result<(), String> {
    log("starting the update installer");
    Command::new(installer)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Whether this copy was set up by the installer, which can then replace it.
pub fn is_installed() -> bool {
    static INSTALLED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        std::env::current_exe().is_ok_and(|exe| exe.with_file_name("unins000.exe").exists())
    });
    REPO.is_some() && *INSTALLED
}

/// An installer that is ready to run.
static DOWNLOADED: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn download_in_background() {
    std::thread::spawn(|| {
        let found = check().and_then(|r| r.map(|r| download(&r)).transpose());
        match found {
            Ok(Some(path)) => {
                log("update downloaded");
                *DOWNLOADED.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
            }
            Ok(None) => log("no update"),
            Err(e) => log(&format!("update check failed: {e}")),
        }
    });
}

pub fn install_downloaded() {
    let ready = DOWNLOADED.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(path) = ready
        && let Err(e) = install(&path)
    {
        log(&format!("cannot start the update: {e}"));
    }
}

/// No key press or mouse movement for a minute.
pub fn user_is_idle() -> bool {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        GetLastInputInfo(&mut last).as_bool() && GetTickCount().wrapping_sub(last.dwTime) >= IDLE_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{"tag_name": "v1.10.0", "assets": [
        {"name": "other.zip", "browser_download_url": "https://x", "digest": null},
        {"name": "typev-setup.exe", "digest": "sha256:ABCD",
         "browser_download_url": "https://github.com/me/typev/releases/download/v1.10.0/typev-setup.exe"}]}"#;

    #[test]
    fn versions_compare_by_number() {
        let v = |s| Version::parse(s).unwrap();
        assert!(v("v1.10.0") > v("1.9.9"));
        assert_eq!(v("v0.1.0").to_string(), "0.1.0");
        for bad in ["1.2", "1.2.3.4", "1.2.3-beta", "latest", ""] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_the_installer_from_a_release() {
        let release = read_release(JSON.as_bytes(), "me/typev").unwrap();
        assert_eq!(release.version, Version(1, 10, 0));
        assert_eq!(release.sha256, "abcd");
    }

    #[test]
    fn refuses_releases_it_cannot_trust() {
        assert!(read_release(JSON.as_bytes(), "someone/else").is_err());
        assert!(read_release(JSON.replace("sha256:", "md5:").as_bytes(), "me/typev").is_err());
        assert!(read_release(JSON.replace("setup", "x").as_bytes(), "me/typev").is_err());
        assert!(read_release(b"oops", "me/typev").is_err());
    }

    #[test]
    fn own_errors_are_translated() {
        let errors = [
            read_release(JSON.as_bytes(), "someone/else").unwrap_err(),
            read_release(JSON.replace("sha256:", "md5:").as_bytes(), "me/typev").unwrap_err(),
            read_release(JSON.replace("setup", "x").as_bytes(), "me/typev").unwrap_err(),
            read_release(JSON.replace("v1", "beta").as_bytes(), "me/typev").unwrap_err(),
            verify(b"abc", "").unwrap_err(),
        ];
        for e in errors {
            assert_eq!(explain(&e, Language::English), e);
            assert_ne!(explain(&e, Language::Vietnamese), e);
        }
    }

    #[test]
    fn checks_the_download() {
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify(b"abc", sha).is_ok());
        assert!(verify(b"abd", sha).is_err());
    }

    /// Needs the network and a published release:
    /// `$env:TYPEV_TEST_REPO = 'owner/typev'; cargo test -- --ignored`
    #[test]
    #[ignore]
    fn downloads_the_published_installer() {
        let repo = std::env::var("TYPEV_TEST_REPO").unwrap();
        let path = download(&latest(&repo).unwrap()).unwrap();
        assert!(std::fs::read(&path).unwrap().starts_with(b"MZ"));
        std::fs::remove_file(path).unwrap();
    }
}
