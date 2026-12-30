use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::model::{Bucket, Package, Scanner, Source, TrashitError, UsageStats};
use crate::scanners::{command_exists, dir_size_bytes, is_safe_npm_name, run_cmd};

pub struct NpmScanner;

impl Scanner for NpmScanner {
    fn source(&self) -> Source {
        Source::Npm
    }

    fn is_available(&self) -> bool {
        command_exists("npm")
    }

    fn scan(&self) -> Result<Vec<Package>, TrashitError> {
        let raw = run_cmd("npm", &["list", "-g", "--depth=0", "--json"])?;
        let root_dir = run_cmd("npm", &["root", "-g"])
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        parse_npm_json(&raw, root_dir.as_deref())
    }
}

pub fn parse_npm_json(raw: &str, root_dir: Option<&Path>) -> Result<Vec<Package>, TrashitError> {
    let val: Value = serde_json::from_str(raw)
        .map_err(|e| TrashitError::Scan(format!("invalid npm JSON: {e}")))?;

    let Some(deps) = val.get("dependencies").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };

    let mut pkgs = Vec::new();
    for (name, entry) in deps {
        if !is_safe_npm_name(name) {
            continue;
        }
        let version = entry
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let pkg_dir = root_dir.map(|r| r.join(name));
        let size_bytes = pkg_dir.as_deref().map(dir_size_bytes).unwrap_or(0);
        let binary_names = pkg_dir
            .as_deref()
            .map(|d| read_npm_bins(d, name))
            .unwrap_or_default();

        pkgs.push(Package {
            display_name: name.clone(),
            remove_cmd_arg: name.clone(),
            description: format!("npm global package ({name})"),
            name: name.clone(),
            version,
            size_bytes,
            install_date: String::new(),
            install_epoch: None,
            required_by: Vec::new(),
            optional_for: Vec::new(),
            binary_names,
            source: Source::Npm,
            bucket: Bucket::Cli,
            usage: UsageStats::default(),
            pinned: false,
        });
    }

    Ok(pkgs)
}

fn read_npm_bins(pkg_dir: &Path, pkg_name: &str) -> Vec<String> {
    let Ok(raw) = std::fs::read_to_string(pkg_dir.join("package.json")) else {
        return Vec::new();
    };
    let Ok(meta) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    match meta.get("bin") {
        Some(Value::String(_)) => {
            let base = pkg_name.rsplit('/').next().unwrap_or(pkg_name);
            vec![base.to_string()]
        }
        Some(Value::Object(map)) => {
            let mut bins: Vec<String> = map.keys().cloned().collect();
            bins.sort();
            bins
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_npm_global_json() {
        let raw = r#"{
            "name": "lib",
            "dependencies": {
                "typescript": { "version": "5.7.2" },
                "@scope/cli": { "version": "1.2.3" }
            }
        }"#;

        let base = std::env::temp_dir().join(format!(
            "trashit-test-npm-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let ts_dir = base.join("typescript");
        std::fs::create_dir_all(&ts_dir).expect("mkdir");
        std::fs::write(ts_dir.join("tsc.js"), vec![0u8; 4096]).expect("write");
        std::fs::write(
            ts_dir.join("package.json"),
            r#"{"name":"typescript","bin":{"tsc":"bin/tsc","tsserver":"bin/tsserver"}}"#,
        )
        .expect("write package.json");

        let pkgs = parse_npm_json(raw, Some(&base)).expect("parse npm");
        assert_eq!(pkgs.len(), 2);

        let ts = pkgs.iter().find(|p| p.name == "typescript").unwrap();
        assert_eq!(ts.version, "5.7.2");
        assert_eq!(ts.size_bytes, 4096 + 71);
        assert_eq!(ts.binary_names, vec!["tsc", "tsserver"]);
        assert_eq!(ts.source, Source::Npm);
        assert_eq!(ts.bucket, Bucket::Cli);

        let scoped = pkgs.iter().find(|p| p.name == "@scope/cli").unwrap();
        assert_eq!(scoped.version, "1.2.3");
        assert_eq!(scoped.remove_cmd_arg, "@scope/cli");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn handles_malformed_npm_json() {
        assert!(parse_npm_json("not json", None).is_err());
    }
}
