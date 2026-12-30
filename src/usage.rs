use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::model::{Package, UsageStats};

const WRAPPERS: &[&str] = &["sudo", "env", "command", "exec", "nohup", "time", "builtin"];
const MAX_HISTORY_BYTES: u64 = 32 * 1024 * 1024;

pub fn collect_usage(track_history: bool, custom_paths: &[String]) -> HashMap<String, UsageStats> {
    let mut stats = HashMap::new();
    if !track_history {
        return stats;
    }

    for path in default_history_paths() {
        parse_history_file(&path, &mut stats);
    }
    for raw in custom_paths {
        let expanded = expand_tilde(raw);
        parse_history_file(&expanded, &mut stats);
    }
    stats
}

pub fn apply_usage(packages: &mut [Package], usage: &HashMap<String, UsageStats>) {
    for pkg in packages {
        let mut total_hits = 0u64;
        let mut latest: Option<u64> = None;

        let candidates: Vec<&str> = if pkg.binary_names.is_empty() {
            vec![pkg.name.as_str()]
        } else {
            pkg.binary_names.iter().map(String::as_str).collect()
        };

        for bin in candidates {
            if let Some(entry) = usage.get(bin) {
                total_hits = total_hits.saturating_add(entry.hits);
                latest = match (latest, entry.last_seen) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                };
            }
        }

        pkg.usage = UsageStats {
            hits: total_hits,
            last_seen: latest,
        };
    }
}

pub fn candidate_history_paths(custom_paths: &[String]) -> Vec<PathBuf> {
    let mut paths = default_history_paths();
    for raw in custom_paths {
        paths.push(expand_tilde(raw));
    }
    paths
}

fn default_history_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        paths.push(home.join(".zsh_history"));
        paths.push(home.join(".bash_history"));
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty() && p.is_absolute())
        {
            paths.push(xdg.join("fish/fish_history"));
        } else {
            paths.push(home.join(".local/share/fish/fish_history"));
        }
    }
    paths
}

fn expand_tilde(raw: &str) -> PathBuf {
    if raw == "~" {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home);
        }
    } else if let Some(rest) = raw.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(raw)
}

pub fn parse_history_file(path: &Path, stats: &mut HashMap<String, UsageStats>) {
    let Ok(mut file) = File::open(path) else {
        return;
    };
    let Ok(meta) = file.metadata() else {
        return;
    };
    if !meta.is_file() {
        return;
    }
    if meta.len() > MAX_HISTORY_BYTES {
        let _ = file.seek(SeekFrom::Start(meta.len() - MAX_HISTORY_BYTES));
    }
    let mut bytes = Vec::new();
    if file
        .take(MAX_HISTORY_BYTES)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return;
    }
    let content = String::from_utf8_lossy(&bytes);
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if name.contains("fish") {
        parse_fish_history(&content, stats);
    } else if name.contains("zsh") {
        parse_zsh_history(&content, stats);
    } else if name.contains("bash") {
        parse_bash_history(&content, stats);
    } else if content.lines().take(5).any(|l| l.starts_with("- cmd:")) {
        parse_fish_history(&content, stats);
    } else if content.lines().take(5).any(|l| l.starts_with(": ")) {
        parse_zsh_history(&content, stats);
    } else {
        parse_bash_history(&content, stats);
    }
}

fn ends_with_line_continuation(s: &str) -> bool {
    let trailing_bs = s.bytes().rev().take_while(|&b| b == b'\\').count();
    trailing_bs % 2 == 1
}

pub fn parse_zsh_history(content: &str, stats: &mut HashMap<String, UsageStats>) {
    let mut continued = false;

    for line in content.lines() {
        if continued {
            continued = ends_with_line_continuation(line);
            continue;
        }
        if let Some(rest) = line.strip_prefix(": ") {
            if let Some((meta, cmd)) = rest.split_once(';') {
                let ts = meta
                    .split(':')
                    .next()
                    .and_then(|s| s.trim().parse::<u64>().ok());
                record_command_line(cmd, ts, stats);
                continued = ends_with_line_continuation(cmd);
                continue;
            }
        }
        record_command_line(line, None, stats);
        continued = ends_with_line_continuation(line);
    }
}

pub fn parse_bash_history(content: &str, stats: &mut HashMap<String, UsageStats>) {
    let mut pending_ts: Option<u64> = None;
    let mut continued = false;

    for line in content.lines() {
        if continued {
            continued = ends_with_line_continuation(line);
            continue;
        }
        let trimmed = line.trim();
        if let Some(ts_str) = trimmed.strip_prefix('#') {
            if !ts_str.is_empty() && ts_str.bytes().all(|b| b.is_ascii_digit()) {
                pending_ts = ts_str.parse::<u64>().ok();
                continue;
            }
        }
        record_command_line(trimmed, pending_ts, stats);
        continued = ends_with_line_continuation(trimmed);
        pending_ts = None;
    }
}

pub fn parse_fish_history(content: &str, stats: &mut HashMap<String, UsageStats>) {
    let mut pending_cmd: Option<String> = None;

    for line in content.lines() {
        if let Some(cmd) = line.strip_prefix("- cmd:") {
            if let Some(prev) = pending_cmd.take() {
                record_command_line(&prev, None, stats);
            }
            let unescaped = unescape_fish_cmd(cmd.trim());
            pending_cmd = Some(unescaped);
        } else if let Some(when_str) = line.trim_start().strip_prefix("when:") {
            let ts = when_str.trim().parse::<u64>().ok();
            if let Some(cmd) = pending_cmd.take() {
                record_command_line(&cmd, ts, stats);
            }
        }
    }

    if let Some(last) = pending_cmd.take() {
        record_command_line(&last, None, stats);
    }
}

fn unescape_fish_cmd(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn record_command_line(line: &str, ts: Option<u64>, stats: &mut HashMap<String, UsageStats>) {
    for segment in split_segments(line) {
        if let Some(bin) = extract_binary_name(segment) {
            let entry = stats.entry(bin.to_string()).or_default();
            entry.hits = entry.hits.saturating_add(1);
            if let Some(t) = ts {
                entry.last_seen = Some(entry.last_seen.map_or(t, |prev| prev.max(t)));
            }
        }
    }
}

fn split_segments(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;

    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b'\'' if !in_double => in_single = !in_single,
            b'"' if !in_single => in_double = !in_double,
            b'\\' if !in_single => {
                i += 2;
                continue;
            }
            b';' | b'|' | b'\n' if !in_single && !in_double => {
                out.push(&line[start..i]);
                if b == b'|' && i + 1 < bytes.len() && bytes[i + 1] == b'|' {
                    i += 1;
                }
                start = i + 1;
            }
            b'&' if !in_single && !in_double => {
                let prev = if i > 0 { bytes[i - 1] } else { 0 };
                let next = if i + 1 < bytes.len() { bytes[i + 1] } else { 0 };
                if next == b'&' {
                    out.push(&line[start..i]);
                    i += 1;
                    start = i + 1;
                } else if prev != b'>' && prev != b'<' && next != b'>' {
                    out.push(&line[start..i]);
                    start = i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    if start < line.len() {
        out.push(&line[start..]);
    }
    out
}

fn extract_binary_name(segment: &str) -> Option<&str> {
    let mut skip_next = false;
    let mut in_wrapper: Option<&str> = None;
    for tok in segment.split_whitespace() {
        if skip_next {
            skip_next = false;
            continue;
        }
        let tok = tok.trim_matches(|c| c == '"' || c == '\'');
        if tok.is_empty() || tok.starts_with('#') {
            return None;
        }
        if let Some(wrapper) = in_wrapper {
            if matches!(
                (wrapper, tok),
                (
                    "sudo",
                    "-u" | "-g" | "-C" | "-h" | "-p" | "-r" | "-t" | "-U"
                ) | ("env", "-u" | "-C" | "-S")
            ) {
                skip_next = true;
                continue;
            }
        }
        // Skip env var assignments like FOO=bar
        if tok.contains('=') && !tok.starts_with('-') && !tok.starts_with('/') {
            continue;
        }
        let base = tok.rsplit('/').next().unwrap_or(tok);
        if base.is_empty() {
            return None;
        }
        if WRAPPERS.contains(&base) {
            in_wrapper = Some(base);
            continue;
        }
        if base.starts_with('-') {
            continue;
        }
        if base
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.+".contains(&b))
        {
            return Some(base);
        }
        return None;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Bucket, Source};

    #[test]
    fn parses_zsh_extended_and_plain_history() {
        let raw = "\
: 1700000100:0;sudo pacman -Syu
: 1700000200:0;rg pattern | bat
git status && nvim src/main.rs
";
        let mut stats = HashMap::new();
        parse_zsh_history(raw, &mut stats);

        assert_eq!(stats["pacman"].hits, 1);
        assert_eq!(stats["pacman"].last_seen, Some(1_700_000_100));
        assert_eq!(stats["rg"].hits, 1);
        assert_eq!(stats["bat"].hits, 1);
        assert_eq!(stats["bat"].last_seen, Some(1_700_000_200));
        assert_eq!(stats["git"].hits, 1);
        assert_eq!(stats["git"].last_seen, None);
        assert_eq!(stats["nvim"].hits, 1);
    }

    #[test]
    fn parses_bash_history_with_optional_timestamps() {
        let raw = "\
#1700000500
FOO=1 /usr/bin/htop
ls -la
";
        let mut stats = HashMap::new();
        parse_bash_history(raw, &mut stats);

        assert_eq!(stats["htop"].hits, 1);
        assert_eq!(stats["htop"].last_seen, Some(1_700_000_500));
        assert_eq!(stats["ls"].hits, 1);
        assert_eq!(stats["ls"].last_seen, None);
    }

    #[test]
    fn parses_fish_history_and_applies_to_packages() {
        let raw = "\
- cmd: fd Cargo.toml
  when: 1700000900
- cmd: fd -e rs
  when: 1700001000
- cmd: ls
";
        let mut stats = HashMap::new();
        parse_fish_history(raw, &mut stats);

        assert_eq!(stats["fd"].hits, 2);
        assert_eq!(stats["fd"].last_seen, Some(1_700_001_000));
        assert_eq!(stats["ls"].hits, 1);

        let mut pkgs = vec![Package {
            name: "fd".to_string(),
            display_name: "fd".to_string(),
            version: "10.0".to_string(),
            description: String::new(),
            size_bytes: 100,
            install_date: String::new(),
            install_epoch: None,
            required_by: Vec::new(),
            optional_for: Vec::new(),
            binary_names: vec!["fd".to_string()],
            source: Source::Native,
            bucket: Bucket::Cli,
            usage: UsageStats::default(),
            pinned: false,
            remove_cmd_arg: "fd".to_string(),
        }];
        apply_usage(&mut pkgs, &stats);
        assert_eq!(pkgs[0].usage.hits, 2);
        assert_eq!(pkgs[0].usage.last_seen, Some(1_700_001_000));
    }
}
