//! Settings stored in `%APPDATA%\typev\config.toml`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use serde::{Deserialize, Serialize};

use crate::engine::{Method, ToneStyle};
use crate::hotkey::Hotkey;
use crate::language::Language;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub language: Language,
    /// With `remember_apps`, only for apps where the user never switched.
    pub vietnamese: bool,
    pub method: Method,
    pub tone_style: ToneStyle,
    /// Turns Vietnamese on and off.
    pub hotkey: Hotkey,
    /// Program names, such as `game.exe`, where typev stays out of the way.
    pub off_apps: Vec<String>,
    pub auto_update: bool,
    /// Keep Vietnamese on or off separately for each app.
    pub remember_apps: bool,
    /// Whether Vietnamese was last on, by lowercase program name.
    pub app_states: BTreeMap<String, bool>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: Language::default(),
            vietnamese: true,
            method: Method::default(),
            tone_style: ToneStyle::default(),
            hotkey: Hotkey::default(),
            off_apps: Vec::new(),
            auto_update: true,
            remember_apps: true,
            app_states: BTreeMap::new(),
        }
    }
}

impl Config {
    /// Whether Vietnamese is on in `app`, or in general without one.
    pub fn vietnamese_in(&self, app: Option<&str>) -> bool {
        app.filter(|_| self.remember_apps)
            .and_then(|exe| self.app_states.get(&exe.to_lowercase()).copied())
            .unwrap_or(self.vietnamese)
    }

    pub fn set_vietnamese_in(&mut self, app: Option<&str>, on: bool) {
        match app.filter(|_| self.remember_apps) {
            Some(exe) => {
                self.app_states.insert(exe.to_lowercase(), on);
            }
            None => self.vietnamese = on,
        }
    }

    /// Turning this off also forgets what was remembered.
    pub fn set_remember_apps(&mut self, on: bool) {
        self.remember_apps = on;
        if !on {
            self.app_states.clear();
        }
    }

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
    fn each_app_keeps_its_own_state() {
        let mut c = Config::default();
        c.set_vietnamese_in(Some("Code.exe"), false);
        assert!(!c.vietnamese_in(Some("code.EXE")));
        assert!(c.vietnamese_in(Some("zalo.exe")) && c.vietnamese_in(None));
        // The general state does not change an app the user has switched.
        c.set_vietnamese_in(Some("zalo.exe"), true);
        c.set_vietnamese_in(None, false);
        assert!(c.vietnamese_in(Some("zalo.exe")) && !c.vietnamese_in(Some("new.exe")));
    }

    #[test]
    fn one_state_for_all_apps_when_not_remembering() {
        let mut c = Config::default();
        c.set_vietnamese_in(Some("code.exe"), false);
        c.set_remember_apps(false);
        assert!(c.vietnamese_in(Some("code.exe")));
        c.set_vietnamese_in(Some("code.exe"), false);
        assert!(!c.vietnamese && !c.vietnamese_in(Some("zalo.exe")));
        c.set_remember_apps(true);
        assert!(c.app_states.is_empty());
    }

    #[test]
    fn saves_and_loads() {
        let path = temp_config("round-trip");
        assert_eq!(load(&path).unwrap(), Config::default());
        update(&path, |c| c.set_off("a.exe", true)).unwrap();
        update(&path, |c| c.set_vietnamese_in(Some("My App.exe"), false)).unwrap();
        update(&path, |c| c.hotkey = Hotkey::CtrlAltV).unwrap();
        update(&path, |c| c.language = Language::Vietnamese).unwrap();
        let saved = update(&path, |c| c.method = Method::Vni).unwrap();
        assert_eq!(saved.hotkey, Hotkey::CtrlAltV);
        assert_eq!(saved.language, Language::Vietnamese);
        assert!(!saved.vietnamese_in(Some("my app.exe")));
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
        assert_eq!(c.hotkey, Hotkey::CtrlShift);
        assert!(c.vietnamese && c.auto_update && c.remember_apps);
    }
}
