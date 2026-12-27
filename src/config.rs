//! Settings stored in `%APPDATA%\typev\config.toml`.

use std::path::{Path, PathBuf};
use std::{env, fs, io};

use serde::{Deserialize, Serialize};

use crate::engine::{Method, ToneStyle};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub vietnamese: bool,
    pub method: Method,
    pub tone_style: ToneStyle,
    /// Give back English words that Telex or VNI changed.
    pub restore_english: bool,
    /// Program names, such as `game.exe`, where typev stays out of the way.
    pub off_apps: Vec<String>,
    pub auto_update: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            vietnamese: true,
            method: Method::default(),
            tone_style: ToneStyle::default(),
            restore_english: true,
            off_apps: Vec::new(),
            auto_update: true,
        }
    }
}

impl Config {
    pub fn is_off(&self, exe: &str) -> bool {
        self.off_apps.iter().any(|a| same_app(a, exe))
    }

    pub fn set_off(&mut self, exe: &str, off: bool) {
        self.off_apps.retain(|a| !same_app(a, exe));
        if off {
            self.off_apps.push(exe.to_owned());
            self.off_apps.sort_by_key(|a| a.to_lowercase());
        }
    }
}

fn same_app(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// `TYPEV_CONFIG_DIR` overrides the folder, so tests can use their own.
pub fn path() -> PathBuf {
    let dir = env::var_os("TYPEV_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join("typev"));
    dir.join("config.toml")
}

/// Reads the config. A missing file gives the defaults; a broken one is kept
/// as `config.toml.bad` and replaced by the defaults.
pub fn load(path: &Path) -> io::Result<Config> {
    let bytes = match fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Config::default()),
        other => other?,
    };
    let parsed = std::str::from_utf8(&bytes).ok().and_then(|text| toml::from_str(text).ok());
    match parsed {
        Some(config) => Ok(config),
        None => {
            fs::rename(path, path.with_extension("toml.bad"))?;
            Ok(Config::default())
        }
    }
}

/// Applies one change to the latest saved config, so the tray and the
/// settings window never overwrite each other's changes.
pub fn update(path: &Path, change: impl FnOnce(&mut Config)) -> io::Result<Config> {
    let mut config = load(path)?;
    change(&mut config);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let text = toml::to_string_pretty(&config).map_err(io::Error::other)?;
    // One temp file per process: the tray and the window may save at once.
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temp, text)?;
    fs::rename(&temp, path)?;
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_config(name: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("typev-test-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir.join("config.toml")
    }

    #[test]
    fn off_list_matches_by_name_ignoring_case() {
        let mut c = Config::default();
        c.set_off("Game.exe", true);
        c.set_off("GAME.EXE", true);
        assert_eq!(c.off_apps, ["GAME.EXE"]);
        assert!(c.is_off("game.exe"));
        assert!(!c.is_off("game2.exe"));
        c.set_off("game.exe", false);
        assert!(c.off_apps.is_empty());
    }

    #[test]
    fn saves_and_loads() {
        let path = temp_config("round-trip");
        assert_eq!(load(&path).unwrap(), Config::default());
        update(&path, |c| c.set_off("a.exe", true)).unwrap();
        let saved = update(&path, |c| c.method = Method::Vni).unwrap();
        assert_eq!(saved.off_apps, ["a.exe"]);
        assert_eq!(load(&path).unwrap(), saved);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn broken_file_is_backed_up() {
        let path = temp_config("broken");
        fs::write(&path, "method = 12 oops").unwrap();
        assert_eq!(load(&path).unwrap(), Config::default());
        assert!(path.with_extension("toml.bad").exists());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn missing_fields_use_defaults() {
        let c: Config = toml::from_str("method = \"vni\"").unwrap();
        assert_eq!(c.method, Method::Vni);
        assert!(c.vietnamese && c.auto_update && c.restore_english);
    }
}
