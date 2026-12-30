use std::collections::{HashMap, HashSet};

use crate::model::{parse_size_bytes, Bucket, Package, Scanner, Source, TrashitError, UsageStats};
use crate::scanners::{command_exists, days_from_civil, run_cmd};

pub struct PacmanScanner;

const PACMAN_CHUNK_SIZE: usize = 150;

fn run_pacman_chunked(flag: &str, names: &[String], sep: &str) -> Result<String, TrashitError> {
    let mut combined = String::new();
    for chunk in names.chunks(PACMAN_CHUNK_SIZE) {
        let mut args: Vec<&str> = Vec::with_capacity(chunk.len() + 2);
        args.push(flag);
        args.push("--");
        for name in chunk {
            args.push(name.as_str());
        }
        let out = run_cmd("pacman", &args)?;
        if !combined.is_empty() && !out.is_empty() {
            combined.push_str(sep);
        }
        combined.push_str(&out);
    }
    Ok(combined)
}

impl Scanner for PacmanScanner {
    fn source(&self) -> Source {
        Source::Native
    }

    fn is_available(&self) -> bool {
        command_exists("pacman")
    }

    fn scan(&self) -> Result<Vec<Package>, TrashitError> {
        let explicit_raw = run_cmd("pacman", &["-Qqe"])?;
        let explicit_names: Vec<String> = explicit_raw
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with('-'))
            .map(ToOwned::to_owned)
            .collect();
        if explicit_names.is_empty() {
            return Ok(Vec::new());
        }

        let foreign: HashSet<String> = run_cmd("pacman", &["-Qqm"])
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();

        let qi_raw = run_pacman_chunked("-Qi", &explicit_names, "\n\n")?;
        let ql_raw = run_pacman_chunked("-Ql", &explicit_names, "\n")?;
        let ql_info = parse_pacman_ql(&ql_raw);

        let mut pkgs = parse_pacman_qi(&qi_raw, &foreign, &ql_info);
        pkgs.retain(|p| !p.name.is_empty());
        Ok(pkgs)
    }
}

pub fn parse_pacman_ql(ql_output: &str) -> HashMap<String, (Bucket, Vec<String>)> {
    let mut map: HashMap<String, (Bucket, HashSet<String>)> = HashMap::new();

    for line in ql_output.lines() {
        let Some((pkg, path)) = line.split_once(' ') else {
            continue;
        };
        let pkg = pkg.trim();
        let path = path.trim();
        if pkg.is_empty() || path.is_empty() {
            continue;
        }

        let entry = map
            .entry(pkg.to_string())
            .or_insert_with(|| (Bucket::Infra, HashSet::new()));

        if path.starts_with("/usr/share/applications/") && path.ends_with(".desktop") {
            entry.0 = Bucket::Gui;
        } else if !path.ends_with('/')
            && (path.starts_with("/usr/bin/")
                || path.starts_with("/bin/")
                || path.starts_with("/usr/local/bin/")
                || path.starts_with("/usr/sbin/")
                || path.starts_with("/sbin/"))
        {
            if entry.0 != Bucket::Gui {
                entry.0 = Bucket::Cli;
            }
            if let Some(bin) = path.rsplit('/').next() {
                if !bin.is_empty() {
                    entry.1.insert(bin.to_string());
                }
            }
        }
    }

    map.into_iter()
        .map(|(pkg, (bucket, bins))| {
            let mut sorted_bins: Vec<String> = bins.into_iter().collect();
            sorted_bins.sort();
            (pkg, (bucket, sorted_bins))
        })
        .collect()
}

pub fn parse_pacman_qi(
    raw: &str,
    foreign: &HashSet<String>,
    ql_info: &HashMap<String, (Bucket, Vec<String>)>,
) -> Vec<Package> {
    let mut out = Vec::new();
    for block in raw.split("\n\n") {
        let block = block.trim();
        if block.is_empty() {
            continue;
        }

        let mut fields: HashMap<String, String> = HashMap::new();
        let mut last_key: Option<String> = None;

        for line in block.lines() {
            if !line.starts_with(char::is_whitespace) {
                if let Some(idx) = line.find(" : ") {
                    let key = line[..idx].trim().to_string();
                    let val = line[idx + 3..].trim().to_string();
                    last_key = Some(key.clone());
                    fields.insert(key, val);
                    continue;
                }
            }
            if let Some(key) = &last_key {
                if let Some(existing) = fields.get_mut(key) {
                    let cont = line.trim();
                    if !cont.is_empty() {
                        existing.push(' ');
                        existing.push_str(cont);
                    }
                }
            }
        }

        let Some(name) = fields.remove("Name") else {
            continue;
        };
        let version = fields.remove("Version").unwrap_or_default();
        let description = fields.remove("Description").unwrap_or_default();
        let size_bytes = fields
            .get("Installed Size")
            .map(|s| parse_size_bytes(s))
            .unwrap_or(0);
        let install_date = fields.remove("Install Date").unwrap_or_default();
        let install_epoch = parse_install_date_epoch(&install_date);
        let required_by = parse_pkg_list(fields.get("Required By").map(String::as_str));
        let optional_for = parse_pkg_list(fields.get("Optional For").map(String::as_str));

        let source = if foreign.contains(&name) {
            Source::Aur
        } else {
            Source::Native
        };

        let (bucket, binary_names) = ql_info
            .get(&name)
            .cloned()
            .unwrap_or((Bucket::Infra, Vec::new()));

        out.push(Package {
            display_name: name.clone(),
            remove_cmd_arg: name.clone(),
            name,
            version,
            description,
            size_bytes,
            install_date,
            install_epoch,
            required_by,
            optional_for,
            binary_names,
            source,
            bucket,
            usage: UsageStats::default(),
            pinned: false,
        });
    }
    out
}

fn parse_pkg_list(val: Option<&str>) -> Vec<String> {
    let Some(s) = val else {
        return Vec::new();
    };
    let s = s.trim();
    if s.is_empty() || s == "None" {
        return Vec::new();
    }
    s.split_whitespace()
        .map(|tok| tok.split(':').next().unwrap_or(tok).to_string())
        .collect()
}

fn parse_month(s: &str) -> Option<u32> {
    match s {
        "Jan" => Some(1),
        "Feb" => Some(2),
        "Mar" => Some(3),
        "Apr" => Some(4),
        "May" => Some(5),
        "Jun" => Some(6),
        "Jul" => Some(7),
        "Aug" => Some(8),
        "Sep" => Some(9),
        "Oct" => Some(10),
        "Nov" => Some(11),
        "Dec" => Some(12),
        _ => None,
    }
}

fn parse_hms(s: &str) -> Option<(u32, u32, u32)> {
    let mut parts = s.split(':');
    let h: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let sec: u32 = parts.next()?.parse().ok()?;
    Some((h, m, sec))
}

fn days_in_month(year: i64, month: u32) -> u32 {
    let is_leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap => 29,
        2 => 28,
        _ => 0,
    }
}

fn parse_tz_offset_secs(tok: &str) -> Option<i64> {
    if matches!(tok, "UTC" | "GMT" | "Z") {
        return Some(0);
    }
    let sign = if let Some(rest) = tok.strip_prefix('+') {
        (1i64, rest)
    } else {
        (-1i64, tok.strip_prefix('-')?)
    };
    let digits = sign.1.replace(':', "");
    if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hh: i64 = digits[0..2].parse().ok()?;
    let mm: i64 = digits[2..4].parse().ok()?;
    if hh > 23 || mm > 59 {
        return None;
    }
    Some(sign.0 * (hh * 3_600 + mm * 60))
}

/// Parses pacman `LC_ALL=C` Install Date strings into Unix epoch seconds.
/// Supports:
/// - "Tue 29 Dec 2026 10:15:23 PM IST" (12h)
/// - "Tue 29 Dec 2026 22:15:23 +0530" (24h with numeric TZ offset)
/// - "Tue Dec 29 22:15:23 2026" (asctime)
pub fn parse_install_date_epoch(raw: &str) -> Option<u64> {
    let toks: Vec<&str> = raw.split_whitespace().collect();
    if toks.len() < 5 {
        return None;
    }

    let mut tz_offset_secs: i64 = 0;
    let (year, month, day, hour, min, sec) = if let Ok(d) = toks[1].parse::<u32>() {
        let m = parse_month(toks[2])?;
        let y: i64 = toks[3].parse().ok()?;
        let (h, mi, s) = parse_hms(toks[4])?;
        let mut h_adj = h;
        let mut tz_idx = 5;
        if let Some(ampm) = toks.get(5) {
            if *ampm == "PM" || *ampm == "AM" {
                if !(1..=12).contains(&h_adj) {
                    return None;
                }
                if *ampm == "PM" && h_adj < 12 {
                    h_adj += 12;
                } else if *ampm == "AM" && h_adj == 12 {
                    h_adj = 0;
                }
                tz_idx = 6;
            }
        }
        if let Some(tz_tok) = toks.get(tz_idx) {
            if let Some(off) = parse_tz_offset_secs(tz_tok) {
                tz_offset_secs = off;
            }
        }
        (y, m, d, h_adj, mi, s)
    } else {
        let m = parse_month(toks[1])?;
        let d: u32 = toks[2].parse().ok()?;
        let (h, mi, s) = parse_hms(toks[3])?;
        let y: i64 = toks[4].parse().ok()?;
        (y, m, d, h, mi, s)
    };

    let max_day = days_in_month(year, month);
    if hour > 23 || day < 1 || day > max_day || min > 59 || sec > 59 || year < 1970 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    if days < 0 {
        return None;
    }
    let base = (days as u64)
        .checked_mul(86_400)?
        .checked_add((hour as u64) * 3_600)?
        .checked_add((min as u64) * 60)?
        .checked_add(sec as u64)?;
    let adjusted = (base as i128).checked_sub(tz_offset_secs as i128)?;
    if adjusted < 0 {
        return None;
    }
    u64::try_from(adjusted).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ql_buckets_and_binaries() {
        let ql = "\
firefox /usr/bin/firefox
firefox /usr/share/applications/firefox.desktop
ripgrep /usr/bin/rg
ripgrep /usr/share/doc/ripgrep/README.md
git /usr/bin/git
git /usr/bin/git-shell
ttf-dejavu /usr/share/fonts/TTF/DejaVuSans.ttf
";
        let info = parse_pacman_ql(ql);
        assert_eq!(info["firefox"].0, Bucket::Gui);
        assert_eq!(info["firefox"].1, vec!["firefox"]);
        assert_eq!(info["ripgrep"].0, Bucket::Cli);
        assert_eq!(info["ripgrep"].1, vec!["rg"]);
        assert_eq!(info["git"].0, Bucket::Cli);
        assert_eq!(info["git"].1, vec!["git", "git-shell"]);
        assert_eq!(info["ttf-dejavu"].0, Bucket::Infra);
        assert!(info["ttf-dejavu"].1.is_empty());
    }

    #[test]
    fn parses_qi_multiline_and_foreign_source() {
        let raw = "\
Name            : goose-desktop-bin
Version         : 1.50.0-1
Description     : Desktop app
                  for Goose
Installed Size  : 952.85 MiB
Required By     : None
Optional For    : pkg-a  pkg-b
                  pkg-c
Install Date    : Tue 29 Dec 2026 10:15:23 PM IST

Name            : ripgrep
Version         : 14.1.0-1
Description     : Fast grep
Installed Size  : 4.50 MiB
Required By     : my-meta
Optional For    : None
Install Date    : Wed 01 Jan 2025 00:00:00 AM UTC
";
        let mut foreign = HashSet::new();
        foreign.insert("goose-desktop-bin".to_string());
        let mut ql = HashMap::new();
        ql.insert(
            "goose-desktop-bin".to_string(),
            (Bucket::Gui, vec!["goose".to_string()]),
        );
        ql.insert("ripgrep".to_string(), (Bucket::Cli, vec!["rg".to_string()]));

        let pkgs = parse_pacman_qi(raw, &foreign, &ql);
        assert_eq!(pkgs.len(), 2);

        let goose = &pkgs[0];
        assert_eq!(goose.source, Source::Aur);
        assert_eq!(goose.bucket, Bucket::Gui);
        assert_eq!(goose.description, "Desktop app for Goose");
        assert_eq!(goose.optional_for, vec!["pkg-a", "pkg-b", "pkg-c"]);
        assert!(goose.required_by.is_empty());
        assert_eq!(goose.binary_names, vec!["goose"]);
        assert!(goose.install_epoch.is_some());
        assert_eq!(goose.remove_cmd_arg, "goose-desktop-bin");

        let rg = &pkgs[1];
        assert_eq!(rg.source, Source::Native);
        assert_eq!(rg.bucket, Bucket::Cli);
        assert_eq!(rg.required_by, vec!["my-meta"]);
        assert!(rg.optional_for.is_empty());
        assert_eq!(rg.binary_names, vec!["rg"]);
    }

    #[test]
    fn parses_install_date_formats() {
        let pm = parse_install_date_epoch("Tue 29 Dec 2026 10:15:23 PM IST").unwrap();
        let h24 = parse_install_date_epoch("Tue 29 Dec 2026 22:15:23 IST").unwrap();
        let asc = parse_install_date_epoch("Tue Dec 29 22:15:23 2026").unwrap();
        assert_eq!(pm, h24);
        assert_eq!(h24, asc);
        assert_eq!(parse_install_date_epoch("invalid"), None);
        assert_eq!(
            parse_install_date_epoch("Tue 29 Dec 2026 25:00:00 IST"),
            None
        );
        assert_eq!(
            parse_install_date_epoch("Tue 29 Dec 9999999999999 10:00:00 IST"),
            None
        );
        assert_eq!(
            parse_install_date_epoch("Tue 29 Dec 2026 13:00:00 PM IST"),
            None
        );
        assert_eq!(
            parse_install_date_epoch("Fri 31 Feb 2026 10:00:00 UTC"),
            None
        );
        assert_eq!(
            parse_install_date_epoch("Tue 29 Dec 2026 15:30:00 +0530"),
            parse_install_date_epoch("Tue 29 Dec 2026 10:00:00 UTC")
        );
    }

    #[test]
    fn continuation_line_with_colon_stays_in_description() {
        let raw = "\
Name            : demo
Version         : 1.0-1
Description     : First line
                  note : still description
Installed Size  : 1.00 MiB
Required By     : None
Optional For    : None
Install Date    : Tue 29 Dec 2026 10:00:00 AM UTC
";
        let pkgs = parse_pacman_qi(raw, &HashSet::new(), &HashMap::new());
        assert_eq!(pkgs.len(), 1);
        assert_eq!(pkgs[0].description, "First line note : still description");
    }
}
