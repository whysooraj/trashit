use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::model::{Bucket, Package, Scanner, Source, TrashitError, UsageStats};
use crate::scanners::{civil_from_epoch, home_dir};

pub struct AppImageScanner;

impl AppImageScanner {
    fn candidate_dirs() -> Vec<PathBuf> {
        let Some(home) = home_dir() else {
            return Vec::new();
        };
        vec![
            home.join("Applications"),
            home.join(".local/bin"),
            home.join("Downloads"),
        ]
    }
}

impl Scanner for AppImageScanner {
    fn source(&self) -> Source {
        Source::AppImage
    }

    fn is_available(&self) -> bool {
        Self::candidate_dirs().iter().any(|d| d.is_dir())
    }

    fn scan(&self) -> Result<Vec<Package>, TrashitError> {
        let dirs = Self::candidate_dirs();
        let dir_refs: Vec<&Path> = dirs.iter().map(PathBuf::as_path).collect();
        Ok(scan_appimage_dirs(&dir_refs))
    }
}

/// Scans the provided directories non-recursively (depth 1) for `*.AppImage` files.
/// Deduplicates canonical targets and disambiguates colliding stems across directories.
pub fn scan_appimage_dirs(dirs: &[&Path]) -> Vec<Package> {
    let mut pkgs = Vec::new();
    let mut seen_canonical: HashSet<PathBuf> = HashSet::new();
    let mut seen_names: HashSet<String> = HashSet::new();

    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !file_name.to_ascii_lowercase().ends_with(".appimage") {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let canonical = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if !seen_canonical.insert(canonical) {
                continue;
            }

            let install_epoch = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs());

            let install_date = install_epoch
                .map(|ts| {
                    let (y, m, d) = civil_from_epoch(ts);
                    format!("{y:04}-{m:02}-{d:02}")
                })
                .unwrap_or_default();

            let stem = strip_appimage_ext(file_name);
            let name = if seen_names.insert(stem.to_string()) {
                stem.to_string()
            } else {
                let parent = path
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or("dup");
                let candidate = format!("{stem} ({parent})");
                if seen_names.insert(candidate.clone()) {
                    candidate
                } else {
                    path.to_string_lossy().into_owned()
                }
            };
            let full_path = path.to_string_lossy().into_owned();

            pkgs.push(Package {
                display_name: name.clone(),
                name,
                version: String::new(),
                description: format!("AppImage ({full_path})"),
                size_bytes: meta.len(),
                install_date,
                install_epoch,
                required_by: Vec::new(),
                optional_for: Vec::new(),
                binary_names: vec![file_name.to_string()],
                source: Source::AppImage,
                bucket: Bucket::Gui,
                usage: UsageStats::default(),
                pinned: false,
                remove_cmd_arg: full_path,
            });
        }
    }

    pkgs
}

fn strip_appimage_ext(file_name: &str) -> &str {
    let lower = file_name.to_ascii_lowercase();
    if lower.ends_with(".appimage") && file_name.len() > 9 {
        &file_name[..file_name.len() - 9]
    } else {
        file_name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_appimages_non_recursively() {
        let base = std::env::temp_dir().join(format!(
            "trashit-test-appimage-{}",
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let nested = base.join("nested");
        std::fs::create_dir_all(&nested).expect("mkdir");
        let app = base.join("Obsidian-1.7.AppImage");
        std::fs::write(&app, vec![0u8; 8192]).expect("write appimage");
        std::fs::write(base.join("notes.txt"), b"ignore").expect("write txt");
        std::fs::write(nested.join("Deep.AppImage"), vec![0u8; 1024]).expect("write deep");

        let pkgs = scan_appimage_dirs(&[base.as_path()]);
        assert_eq!(pkgs.len(), 1);
        assert_eq!(pkgs[0].name, "Obsidian-1.7");
        assert_eq!(pkgs[0].size_bytes, 8192);
        assert_eq!(pkgs[0].source, Source::AppImage);
        assert_eq!(pkgs[0].bucket, Bucket::Gui);
        assert!(pkgs[0].install_epoch.is_some());
        assert_eq!(pkgs[0].remove_cmd_arg, app.to_string_lossy());

        let _ = std::fs::remove_dir_all(&base);
    }
}
