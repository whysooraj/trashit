use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::model::{Bucket, Package, Scanner, Source, TrashitError, UsageStats};
use crate::scanners::{
    command_exists, dir_size_bytes, home_dir, is_safe_single_component, run_cmd,
};

pub struct PipxScanner;

impl Scanner for PipxScanner {
    fn source(&self) -> Source {
        Source::Pipx
    }

    fn is_available(&self) -> bool {
        command_exists("pipx")
    }

    fn scan(&self) -> Result<Vec<Package>, TrashitError> {
        let raw = run_cmd("pipx", &["list", "--json"])?;
        let venvs_dir = pipx_venvs_dir();
        parse_pipx_json(&raw, venvs_dir.as_deref())
    }
}

fn pipx_venvs_dir() -> Option<PathBuf> {
    if let Some(venvs) = std::env::var_os("PIPX_LOCAL_VENVS").filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(venvs));
    }
    if let Some(pipx_home) = std::env::var_os("PIPX_HOME").filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(pipx_home).join("venvs"));
    }
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|s| !s.is_empty()) {
        let p = PathBuf::from(xdg);
        if p.is_absolute() {
            return Some(p.join("pipx/venvs"));
        }
    }
    home_dir().map(|h| h.join(".local/share/pipx/venvs"))
}

pub fn parse_pipx_json(raw: &str, venvs_dir: Option<&Path>) -> Result<Vec<Package>, TrashitError> {
    let val: Value = serde_json::from_str(raw)
        .map_err(|e| TrashitError::Scan(format!("invalid pipx JSON: {e}")))?;

    let Some(venvs) = val.get("venvs").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };

    let mut pkgs = Vec::new();
    for (name, entry) in venvs {
        if !is_safe_single_component(name) {
            continue;
        }
        let main = entry.get("metadata").and_then(|m| m.get("main_package"));

        let version = main
            .and_then(|m| m.get("package_version"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let binary_names: Vec<String> = main
            .and_then(|m| m.get("apps"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();

        let size_bytes = venvs_dir
            .map(|d| dir_size_bytes(&d.join(name)))
            .unwrap_or(0);

        pkgs.push(Package {
            display_name: name.clone(),
            remove_cmd_arg: name.clone(),
            description: format!("pipx venv ({name})"),
            name: name.clone(),
            version,
            size_bytes,
            install_date: String::new(),
            install_epoch: None,
            required_by: Vec::new(),
            optional_for: Vec::new(),
            binary_names,
            source: Source::Pipx,
            bucket: Bucket::Cli,
            usage: UsageStats::default(),
            pinned: false,
        });
    }

    Ok(pkgs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pipx_json_fixture() {
        let raw = r#"{
            "pipx_spec_version": "0.1",
            "venvs": {
                "black": {
                    "metadata": {
                        "main_package": {
                            "package": "black",
                            "package_version": "24.10.0",
                            "apps": ["black", "blackd"]
                        }
                    }
                }
            }
        }"#;

        let base = std::env::temp_dir().join(format!(
            "trashit-test-pipx-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let venv = base.join("black");
        std::fs::create_dir_all(&venv).expect("mkdir");
        std::fs::write(venv.join("lib.so"), vec![0u8; 2048]).expect("write");

        let pkgs = parse_pipx_json(raw, Some(&base)).expect("parse pipx");
        assert_eq!(pkgs.len(), 1);
        assert_eq!(pkgs[0].name, "black");
        assert_eq!(pkgs[0].version, "24.10.0");
        assert_eq!(pkgs[0].binary_names, vec!["black", "blackd"]);
        assert_eq!(pkgs[0].size_bytes, 2048);
        assert_eq!(pkgs[0].source, Source::Pipx);
        assert_eq!(pkgs[0].bucket, Bucket::Cli);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn handles_malformed_pipx_json() {
        assert!(parse_pipx_json("{not-json", None).is_err());
    }
}
