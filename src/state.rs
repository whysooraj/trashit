use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::model::TrashitError;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub pinned_packages: BTreeSet<String>,
    pub hidden_packages: BTreeSet<String>,
}

impl State {
    pub fn path() -> PathBuf {
        if let Some(dirs) = ProjectDirs::from("", "", "trashit") {
            dirs.data_local_dir().join("state.toml")
        } else {
            PathBuf::new()
        }
    }

    pub fn load() -> Result<Self, TrashitError> {
        let path = Self::path();
        if path.as_os_str().is_empty() {
            return Err(TrashitError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                "could not resolve XDG data directory ($HOME unset)",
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

    pub fn save(&self) -> Result<(), TrashitError> {
        let path = Self::path();
        if path.as_os_str().is_empty() {
            return Err(TrashitError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                "could not resolve XDG data directory ($HOME unset)",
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
            .unwrap_or("state.toml");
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
            TrashitError::State("could not create unique temporary state file".to_string())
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

    pub fn is_pinned(&self, id: &str) -> bool {
        self.pinned_packages.contains(id)
    }

    pub fn toggle_pin(&mut self, id: &str) -> bool {
        if self.pinned_packages.remove(id) {
            false
        } else {
            self.pinned_packages.insert(id.to_string());
            true
        }
    }

    #[allow(dead_code)]
    pub fn is_hidden(&self, id: &str) -> bool {
        self.hidden_packages.contains(id)
    }

    #[allow(dead_code)]
    pub fn toggle_hide(&mut self, id: &str) -> bool {
        if self.hidden_packages.remove(id) {
            false
        } else {
            self.hidden_packages.insert(id.to_string());
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_state_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("trashit-test-state-{name}-{nanos}.toml"))
    }

    #[test]
    fn atomic_save_and_load_round_trip() {
        let path = temp_state_path("atomic");
        let mut state = State::default();
        assert!(state.toggle_pin("native:firefox"));
        assert!(state.toggle_hide("cargo:old-cli"));
        state.save_to(&path).expect("save");

        let loaded = State::load_from(&path).expect("load");
        assert_eq!(loaded, state);
        assert!(loaded.is_pinned("native:firefox"));
        assert!(loaded.is_hidden("cargo:old-cli"));

        let mut updated = loaded;
        assert!(!updated.toggle_pin("native:firefox"));
        updated.save_to(&path).expect("overwrite");
        let reloaded = State::load_from(&path).expect("reload");
        assert!(!reloaded.is_pinned("native:firefox"));
        assert!(reloaded.is_hidden("cargo:old-cli"));

        let _ = fs::remove_file(&path);
    }
}
