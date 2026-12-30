use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::model::{Source, TrashitError};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: String,
    pub default_sort: String,
    pub enabled_sources: BTreeMap<String, bool>,
    pub track_shell_history: bool,
    pub custom_history_paths: Vec<String>,
    pub keybinds: BTreeMap<String, String>,
    pub max_scan_entries: Option<usize>,
}

impl Default for Config {
    fn default() -> Self {
        let mut enabled_sources = BTreeMap::new();
        for source in Source::ALL {
            enabled_sources.insert(source.config_key().to_string(), true);
        }
        Self {
            theme: "obsidian".to_string(),
            default_sort: "size_desc".to_string(),
            enabled_sources,
            track_shell_history: true,
            custom_history_paths: Vec::new(),
            keybinds: BTreeMap::new(),
            max_scan_entries: None,
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        if let Some(dirs) = ProjectDirs::from("", "", "trashit") {
            dirs.config_dir().join("config.toml")
        } else {
            PathBuf::new()
        }
    }

    pub fn load() -> Result<Self, TrashitError> {
        let path = Self::path();
        if path.as_os_str().is_empty() {
            return Err(TrashitError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                "could not resolve XDG config directory ($HOME unset)",
            )));
        }
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Result<Self, TrashitError> {
        match fs::read_to_string(path) {
            Ok(raw) => Ok(toml::from_str(&raw)?),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(TrashitError::Io(err)),
        }
    }

    pub fn save_default_if_missing() -> Result<PathBuf, TrashitError> {
        let path = Self::path();
        if path.as_os_str().is_empty() {
            return Err(TrashitError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                "could not resolve XDG config directory ($HOME unset)",
            )));
        }
        Self::save_default_if_missing_at(&path)
    }

    pub fn save_default_if_missing_at(path: &Path) -> Result<PathBuf, TrashitError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(path) {
            Ok(mut file) => {
                let content = toml::to_string_pretty(&Self::default())?;
                file.write_all(content.as_bytes())?;
                file.sync_all()?;
                Ok(path.to_path_buf())
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => Ok(path.to_path_buf()),
            Err(err) => Err(TrashitError::Io(err)),
        }
    }

    pub fn save(&self) -> Result<(), TrashitError> {
        let path = Self::path();
        if path.as_os_str().is_empty() {
            return Err(TrashitError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                "could not resolve XDG config directory ($HOME unset)",
            )));
        }
        self.save_to(&path)
    }

    /// Atomic write: create exclusive sibling temp file (0o600 on Unix), fsync, rename, fsync parent dir.
    pub fn save_to(&self, path: &Path) -> Result<(), TrashitError> {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let parent = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        fs::create_dir_all(parent)?;

        let content = toml::to_string_pretty(self)?;
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("config.toml");
        let pid = std::process::id();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);

        let mut tmp_path = PathBuf::new();
        let mut file = None;
        for attempt in 0u32..16 {
            let candidate = parent.join(format!(".{file_name}.tmp.{pid}.{nanos}.{attempt}"));
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            match opts.open(&candidate) {
                Ok(f) => {
                    tmp_path = candidate;
                    file = Some(f);
                    break;
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(TrashitError::Io(err)),
            }
        }
        let mut file = file.ok_or_else(|| {
            TrashitError::Io(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "could not create unique temporary config file",
            ))
        })?;

        if let Err(err) = file
            .write_all(content.as_bytes())
            .and_then(|()| file.sync_all())
        {
            drop(file);
            let _ = fs::remove_file(&tmp_path);
            return Err(TrashitError::Io(err));
        }
        drop(file);

        if let Err(err) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(TrashitError::Io(err));
        }
        if let Ok(dir) = File::open(parent) {
            let _ = dir.sync_all();
        }
        Ok(())
    }

    pub fn is_source_enabled(&self, source: Source) -> bool {
        self.enabled_sources
            .get(source.config_key())
            .copied()
            .unwrap_or(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_config_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("trashit-test-config-{name}-{nanos}.toml"))
    }

    #[test]
    fn round_trips_config_toml() {
        let mut cfg = Config {
            theme: "slate".to_string(),
            max_scan_entries: Some(500),
            ..Config::default()
        };
        cfg.enabled_sources.insert("npm".to_string(), false);
        cfg.custom_history_paths.push("~/.hist".to_string());

        let serialized = toml::to_string_pretty(&cfg).expect("serialize");
        let parsed: Config = toml::from_str(&serialized).expect("deserialize");
        assert_eq!(parsed, cfg);
        assert!(parsed.is_source_enabled(Source::Native));
        assert!(!parsed.is_source_enabled(Source::Npm));
    }

    #[test]
    fn saves_default_if_missing_and_loads() {
        let path = temp_config_path("default");
        let _ = fs::remove_file(&path);

        let saved = Config::save_default_if_missing_at(&path).expect("save default");
        assert_eq!(saved, path);
        let loaded = Config::load_from(&path).expect("load");
        assert_eq!(loaded.theme, "obsidian");
        assert!(loaded.track_shell_history);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn load_missing_returns_default() {
        let path = temp_config_path("nonexistent");
        let _ = fs::remove_file(&path);
        let cfg = Config::load_from(&path).expect("load default");
        assert_eq!(cfg, Config::default());
    }
}
