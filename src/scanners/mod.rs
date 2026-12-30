pub mod appimage;
pub mod cargo_pkg;
pub mod flatpak;
pub mod npm;
pub mod pacman;
pub mod pipx;

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use crate::config::Config;
use crate::model::{Package, Scanner, Source, TrashitError, UsageStats};
use crate::state::State;
use crate::usage;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceStatus {
    pub source: Source,
    pub available: bool,
    pub count: usize,
    pub total_bytes: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanReport {
    pub packages: Vec<Package>,
    pub source_statuses: Vec<SourceStatus>,
    pub total_bytes: u64,
    pub truncated: bool,
    pub untruncated_count: usize,
}

pub fn all_scanners() -> Vec<Box<dyn Scanner>> {
    vec![
        Box::new(pacman::PacmanScanner),
        Box::new(flatpak::FlatpakScanner),
        Box::new(cargo_pkg::CargoScanner),
        Box::new(pipx::PipxScanner),
        Box::new(npm::NpmScanner),
        Box::new(appimage::AppImageScanner),
    ]
}

pub fn scan_enabled(
    config: &Config,
    state: &State,
    usage_map: &HashMap<String, UsageStats>,
) -> ScanReport {
    let mut packages = Vec::new();
    let mut statuses = Vec::new();

    for scanner in all_scanners() {
        let src = scanner.source();
        if src == Source::Native {
            let native_on = config.is_source_enabled(Source::Native);
            let aur_on = config.is_source_enabled(Source::Aur);
            let avail = scanner.is_available();

            if !native_on && !aur_on {
                statuses.push(SourceStatus {
                    source: Source::Native,
                    available: avail,
                    count: 0,
                    total_bytes: 0,
                    error: Some("disabled in config".to_string()),
                });
                statuses.push(SourceStatus {
                    source: Source::Aur,
                    available: avail,
                    count: 0,
                    total_bytes: 0,
                    error: Some("disabled in config".to_string()),
                });
                continue;
            }

            if !avail {
                let err = Some("pacman not found in PATH".to_string());
                statuses.push(SourceStatus {
                    source: Source::Native,
                    available: false,
                    count: 0,
                    total_bytes: 0,
                    error: err.clone(),
                });
                statuses.push(SourceStatus {
                    source: Source::Aur,
                    available: false,
                    count: 0,
                    total_bytes: 0,
                    error: err,
                });
                continue;
            }

            match scanner.scan() {
                Ok(found) => {
                    let mut native_count = 0usize;
                    let mut native_bytes = 0u64;
                    let mut aur_count = 0usize;
                    let mut aur_bytes = 0u64;

                    for pkg in found {
                        match pkg.source {
                            Source::Native if native_on => {
                                native_count += 1;
                                native_bytes = native_bytes.saturating_add(pkg.size_bytes);
                                packages.push(pkg);
                            }
                            Source::Aur if aur_on => {
                                aur_count += 1;
                                aur_bytes = aur_bytes.saturating_add(pkg.size_bytes);
                                packages.push(pkg);
                            }
                            _ => {}
                        }
                    }

                    statuses.push(SourceStatus {
                        source: Source::Native,
                        available: true,
                        count: native_count,
                        total_bytes: native_bytes,
                        error: if native_on {
                            None
                        } else {
                            Some("disabled in config".to_string())
                        },
                    });
                    statuses.push(SourceStatus {
                        source: Source::Aur,
                        available: true,
                        count: aur_count,
                        total_bytes: aur_bytes,
                        error: if aur_on {
                            None
                        } else {
                            Some("disabled in config".to_string())
                        },
                    });
                }
                Err(err) => {
                    let msg = err.to_string();
                    statuses.push(SourceStatus {
                        source: Source::Native,
                        available: true,
                        count: 0,
                        total_bytes: 0,
                        error: Some(msg.clone()),
                    });
                    statuses.push(SourceStatus {
                        source: Source::Aur,
                        available: true,
                        count: 0,
                        total_bytes: 0,
                        error: Some(msg),
                    });
                }
            }
            continue;
        }

        let enabled = config.is_source_enabled(src);
        let avail = scanner.is_available();
        if !enabled {
            statuses.push(SourceStatus {
                source: src,
                available: avail,
                count: 0,
                total_bytes: 0,
                error: Some("disabled in config".to_string()),
            });
            continue;
        }
        if !avail {
            statuses.push(SourceStatus {
                source: src,
                available: false,
                count: 0,
                total_bytes: 0,
                error: None,
            });
            continue;
        }

        match scanner.scan() {
            Ok(found) => {
                let count = found.len();
                let bytes = found
                    .iter()
                    .fold(0u64, |acc, p| acc.saturating_add(p.size_bytes));
                packages.extend(found);
                statuses.push(SourceStatus {
                    source: src,
                    available: true,
                    count,
                    total_bytes: bytes,
                    error: None,
                });
            }
            Err(err) => {
                statuses.push(SourceStatus {
                    source: src,
                    available: true,
                    count: 0,
                    total_bytes: 0,
                    error: Some(err.to_string()),
                });
            }
        }
    }

    usage::apply_usage(&mut packages, usage_map);
    for pkg in &mut packages {
        pkg.pinned = state.is_pinned(&pkg.id());
    }

    packages.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.name.cmp(&b.name))
    });

    let untruncated_count = packages.len();
    let mut truncated = false;
    if let Some(max) = config.max_scan_entries {
        if packages.len() > max {
            packages.truncate(max);
            truncated = true;
        }
    }

    let total_bytes = packages
        .iter()
        .fold(0u64, |acc, p| acc.saturating_add(p.size_bytes));

    ScanReport {
        packages,
        source_statuses: statuses,
        total_bytes,
        truncated,
        untruncated_count,
    }
}

pub(crate) fn run_cmd(program: &str, args: &[&str]) -> Result<String, TrashitError> {
    let cmd_str = if args.is_empty() {
        program.to_string()
    } else {
        format!("{program} {}", args.join(" "))
    };
    let output = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| TrashitError::CommandFailed {
            command: cmd_str.clone(),
            reason: e.to_string(),
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let reason = if stderr.is_empty() {
            format!("exit status {}", output.status)
        } else {
            stderr
        };
        return Err(TrashitError::CommandFailed {
            command: cmd_str,
            reason,
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub(crate) fn command_exists(program: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(program);
        if is_executable(&candidate) {
            return true;
        }
    }
    false
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(path) {
        Ok(meta) => meta.is_file() && (meta.permissions().mode() & 0o111 != 0),
        Err(_) => false,
    }
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

pub(crate) fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

pub(crate) fn has_control_chars(s: &str) -> bool {
    s.chars().any(char::is_control)
}

/// Validates a single relative path component with no leading `-` or control characters.
pub(crate) fn is_safe_single_component(name: &str) -> bool {
    if name.is_empty() || name.starts_with('-') || has_control_chars(name) {
        return false;
    }
    let mut comps = Path::new(name).components();
    matches!(comps.next(), Some(Component::Normal(_))) && comps.next().is_none()
}

/// Validates an npm package name: either `pkg` or `@scope/pkg` with safe normal components.
pub(crate) fn is_safe_npm_name(name: &str) -> bool {
    if name.is_empty() || name.starts_with('-') || has_control_chars(name) {
        return false;
    }
    if let Some((scope, pkg)) = name.split_once('/') {
        if !scope.starts_with('@') || scope.len() < 2 || pkg.contains('/') {
            return false;
        }
        return is_safe_single_component(&scope[1..]) && is_safe_single_component(pkg);
    }
    is_safe_single_component(name)
}

const MAX_DIR_ENTRIES: usize = 200_000;

/// Iterative directory size calculation that avoids following symlinks,
/// deduplicates hardlinks by `(dev, ino)` on Unix, and caps total entries.
pub(crate) fn dir_size_bytes(root: &Path) -> u64 {
    let Ok(root_meta) = std::fs::symlink_metadata(root) else {
        return 0;
    };
    if root_meta.is_file() {
        return root_meta.len();
    }
    if !root_meta.is_dir() {
        return 0;
    }

    let mut total = 0u64;
    let mut seen_entries = 0usize;
    let mut stack = vec![root.to_path_buf()];
    let mut visited = HashSet::new();
    #[cfg(unix)]
    let mut seen_inodes: HashSet<(u64, u64)> = HashSet::new();

    while let Some(dir) = stack.pop() {
        if !visited.insert(dir.clone()) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen_entries += 1;
            if seen_entries > MAX_DIR_ENTRIES {
                return total;
            }
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_file() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    if meta.nlink() > 1 && !seen_inodes.insert((meta.dev(), meta.ino())) {
                        continue;
                    }
                }
                total = total.saturating_add(meta.len());
            } else if meta.is_dir() {
                stack.push(path);
            }
        }
    }
    total
}

/// Converts a Gregorian calendar date (year, month 1..=12, day 1..=31) to Unix days since 1970-01-01.
/// Howard Hinnant's civil-from-days inverse formula.
pub(crate) fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let m = month as i64;
    let d = day as i64;
    let y = year - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Converts Unix epoch seconds to `(year, month 1..=12, day 1..=31)`.
pub(crate) fn civil_from_epoch(epoch_secs: u64) -> (i64, u32, u32) {
    let z = (epoch_secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_date_round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_epoch(0), (1970, 1, 1));
        let days = days_from_civil(2026, 12, 29);
        let epoch = (days as u64) * 86_400;
        assert_eq!(civil_from_epoch(epoch), (2026, 12, 29));
    }

    #[test]
    fn dir_size_sums_nested_files() {
        let base = std::env::temp_dir().join(format!(
            "trashit-test-dirsize-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let nested = base.join("sub");
        std::fs::create_dir_all(&nested).expect("mkdir");
        std::fs::write(base.join("a.bin"), vec![0u8; 120]).expect("write a");
        std::fs::write(nested.join("b.bin"), vec![0u8; 300]).expect("write b");

        assert_eq!(dir_size_bytes(&base), 420);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn all_scanners_returns_six_implementations() {
        let scanners = all_scanners();
        assert_eq!(scanners.len(), 6);
        let sources: Vec<Source> = scanners.iter().map(|s| s.source()).collect();
        assert_eq!(
            sources,
            vec![
                Source::Native,
                Source::Flatpak,
                Source::Cargo,
                Source::Pipx,
                Source::Npm,
                Source::AppImage,
            ]
        );
    }

    #[test]
    fn validates_safe_package_names() {
        assert!(is_safe_single_component("black"));
        assert!(!is_safe_single_component("-rf"));
        assert!(!is_safe_single_component("../etc"));
        assert!(!is_safe_single_component("/etc/passwd"));
        assert!(!is_safe_single_component("a/b"));
        assert!(!is_safe_single_component("bad\nname"));

        assert!(is_safe_npm_name("typescript"));
        assert!(is_safe_npm_name("@scope/cli"));
        assert!(!is_safe_npm_name("@scope/../../etc"));
        assert!(!is_safe_npm_name("../evil"));
        assert!(!is_safe_npm_name("--global"));
    }
}
