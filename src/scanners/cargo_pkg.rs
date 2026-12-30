use std::path::{Path, PathBuf};

use crate::model::{Bucket, Package, Scanner, Source, TrashitError, UsageStats};
use crate::scanners::{command_exists, home_dir, is_safe_single_component, run_cmd};

pub struct CargoScanner;

impl Scanner for CargoScanner {
    fn source(&self) -> Source {
        Source::Cargo
    }

    fn is_available(&self) -> bool {
        command_exists("cargo")
    }

    fn scan(&self) -> Result<Vec<Package>, TrashitError> {
        let raw = run_cmd("cargo", &["install", "--list"])?;
        let bin_dir = cargo_bin_dir();
        Ok(parse_cargo_install_list(&raw, bin_dir.as_deref()))
    }
}

fn cargo_bin_dir() -> Option<PathBuf> {
    if let Some(cargo_home) = std::env::var_os("CARGO_HOME").filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(cargo_home).join("bin"));
    }
    home_dir().map(|h| h.join(".cargo/bin"))
}

pub fn parse_cargo_install_list(raw: &str, bin_dir: Option<&Path>) -> Vec<Package> {
    let mut pkgs: Vec<Package> = Vec::new();
    let mut current: Option<(String, String, Vec<String>)> = None;

    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with(char::is_whitespace) {
            if let Some((_, _, bins)) = current.as_mut() {
                let bin = line.trim();
                if !bin.is_empty() {
                    bins.push(bin.to_string());
                }
            }
            continue;
        }

        if let Some((name, version, bins)) = current.take() {
            pkgs.push(build_cargo_pkg(name, version, bins, bin_dir));
        }

        let header = line.trim_end().trim_end_matches(':');
        let mut parts = header.split_whitespace();
        let Some(name) = parts.next() else {
            continue;
        };
        if !is_safe_cargo_name(name) {
            continue;
        }
        let version = parts
            .next()
            .unwrap_or("")
            .trim_start_matches('v')
            .to_string();
        current = Some((name.to_string(), version, Vec::new()));
    }

    if let Some((name, version, bins)) = current.take() {
        pkgs.push(build_cargo_pkg(name, version, bins, bin_dir));
    }

    pkgs
}

fn is_safe_cargo_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn build_cargo_pkg(
    name: String,
    version: String,
    binary_names: Vec<String>,
    bin_dir: Option<&Path>,
) -> Package {
    let size_bytes = if let Some(dir) = bin_dir {
        binary_names.iter().fold(0u64, |acc, bin| {
            if !is_safe_single_component(bin) {
                return acc;
            }
            let meta_len = std::fs::symlink_metadata(dir.join(bin))
                .ok()
                .filter(|m| m.is_file())
                .map(|m| m.len())
                .unwrap_or(0);
            acc.saturating_add(meta_len)
        })
    } else {
        0
    };

    Package {
        display_name: name.clone(),
        remove_cmd_arg: name.clone(),
        description: format!("Cargo binary crate ({name})"),
        name,
        version,
        size_bytes,
        install_date: String::new(),
        install_epoch: None,
        required_by: Vec::new(),
        optional_for: Vec::new(),
        binary_names,
        source: Source::Cargo,
        bucket: Bucket::Cli,
        usage: UsageStats::default(),
        pinned: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cargo_install_list_with_sizes() {
        let base = std::env::temp_dir().join(format!(
            "trashit-test-cargo-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&base).expect("mkdir");
        std::fs::write(base.join("rg"), vec![0u8; 1024]).expect("write rg");
        std::fs::write(base.join("foo-a"), vec![0u8; 200]).expect("write foo-a");
        std::fs::write(base.join("foo-b"), vec![0u8; 300]).expect("write foo-b");

        let raw = "\
ripgrep v14.1.0:
    rg
my-suite v0.2.3 (/tmp/local):
    foo-a
    foo-b
";
        let pkgs = parse_cargo_install_list(raw, Some(&base));
        assert_eq!(pkgs.len(), 2);

        assert_eq!(pkgs[0].name, "ripgrep");
        assert_eq!(pkgs[0].version, "14.1.0");
        assert_eq!(pkgs[0].binary_names, vec!["rg"]);
        assert_eq!(pkgs[0].size_bytes, 1024);
        assert_eq!(pkgs[0].source, Source::Cargo);
        assert_eq!(pkgs[0].bucket, Bucket::Cli);

        assert_eq!(pkgs[1].name, "my-suite");
        assert_eq!(pkgs[1].version, "0.2.3");
        assert_eq!(pkgs[1].binary_names, vec!["foo-a", "foo-b"]);
        assert_eq!(pkgs[1].size_bytes, 500);

        let _ = std::fs::remove_dir_all(&base);
    }
}
