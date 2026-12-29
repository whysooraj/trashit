use std::collections::{HashMap, HashSet};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Native,
    Aur,
    Flatpak,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Native => "native",
            Source::Aur => "aur",
            Source::Flatpak => "flatpak",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bucket {
    Gui,
    Cli,
    Infra,
}

impl Bucket {
    pub fn label(self) -> &'static str {
        match self {
            Bucket::Gui => "GUI",
            Bucket::Cli => "CLI",
            Bucket::Infra => "Infra",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Package {
    pub name: String,
    pub display_name: String,
    pub version: String,
    pub description: String,
    pub size_bytes: u64,
    pub install_date: String,
    pub install_sort_key: String,
    pub required_by: Vec<String>,
    pub optional_for: Vec<String>,
    pub source: Source,
    pub bucket: Bucket,
}

impl Package {
    pub fn has_dependents(&self) -> bool {
        !self.required_by.is_empty()
    }
}

fn run_cmd(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub fn scan_all() -> Result<Vec<Package>, String> {
    let mut packages = scan_pacman()?;
    packages.extend(scan_flatpak());
    packages.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then_with(|| a.name.cmp(&b.name)));
    Ok(packages)
}

fn scan_pacman() -> Result<Vec<Package>, String> {
    let explicit_raw = run_cmd("pacman", &["-Qqe"])
        .ok_or_else(|| "Failed to run `pacman -Qqe`".to_string())?;
    let explicit_names: Vec<String> = explicit_raw
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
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

    let mut qi_args: Vec<&str> = Vec::with_capacity(explicit_names.len() + 1);
    qi_args.push("-Qi");
    for name in &explicit_names {
        qi_args.push(name.as_str());
    }
    let qi_raw = run_cmd("pacman", &qi_args)
        .ok_or_else(|| "Failed to run `pacman -Qi`".to_string())?;

    let mut ql_args: Vec<&str> = Vec::with_capacity(explicit_names.len() + 1);
    ql_args.push("-Ql");
    for name in &explicit_names {
        ql_args.push(name.as_str());
    }
    let ql_raw = run_cmd("pacman", &ql_args).unwrap_or_default();
    let buckets = classify_from_ql(&ql_raw);

    let mut pkgs = parse_pacman_qi(&qi_raw, &foreign, &buckets);
    pkgs.retain(|p| !p.name.is_empty());
    Ok(pkgs)
}

fn scan_flatpak() -> Vec<Package> {
    let Some(raw) = run_cmd(
        "flatpak",
        &[
            "list",
            "--app",
            "--columns=application,name,size,version",
        ],
    ) else {
        return Vec::new();
    };
    raw.lines()
        .filter_map(|line| {
            let mut cols = line.split('\t');
            let app_id = cols.next()?.trim();
            if app_id.is_empty() {
                return None;
            }
            let display = cols.next().unwrap_or(app_id).trim();
            let size_str = cols.next().unwrap_or("0").trim();
            let version = cols.next().unwrap_or("").trim();
            Some(Package {
                name: app_id.to_string(),
                display_name: if display.is_empty() {
                    app_id.to_string()
                } else {
                    display.to_string()
                },
                version: version.to_string(),
                description: format!("Flatpak application ({app_id})"),
                size_bytes: parse_size_bytes(size_str),
                install_date: String::new(),
                install_sort_key: String::new(),
                required_by: Vec::new(),
                optional_for: Vec::new(),
                source: Source::Flatpak,
                bucket: Bucket::Gui,
            })
        })
        .collect()
}

pub fn classify_from_ql(ql_output: &str) -> HashMap<String, Bucket> {
    let mut map: HashMap<String, Bucket> = HashMap::new();
    for line in ql_output.lines() {
        let Some((pkg, path)) = line.split_once(' ') else {
            continue;
        };
        let path = path.trim();
        let next = if path.starts_with("/usr/share/applications/") && path.ends_with(".desktop") {
            Some(Bucket::Gui)
        } else if (path.starts_with("/usr/bin/")
            || path.starts_with("/bin/")
            || path.starts_with("/usr/local/bin/"))
            && !path.ends_with('/')
        {
            Some(Bucket::Cli)
        } else {
            None
        };
        let entry = map.entry(pkg.to_string()).or_insert(Bucket::Infra);
        if let Some(candidate) = next {
            *entry = merge_bucket(*entry, candidate);
        }
    }
    map
}

fn merge_bucket(existing: Bucket, candidate: Bucket) -> Bucket {
    match (existing, candidate) {
        (Bucket::Gui, _) | (_, Bucket::Gui) => Bucket::Gui,
        (Bucket::Cli, _) | (_, Bucket::Cli) => Bucket::Cli,
        _ => Bucket::Infra,
    }
}

pub fn parse_pacman_qi(
    raw: &str,
    foreign: &HashSet<String>,
    buckets: &HashMap<String, Bucket>,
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
            if let Some(idx) = line.find(" : ") {
                let key = line[..idx].trim().to_string();
                let val = line[idx + 3..].trim().to_string();
                last_key = Some(key.clone());
                fields.insert(key, val);
            } else if let Some(key) = &last_key {
                if let Some(existing) = fields.get_mut(key) {
                    existing.push(' ');
                    existing.push_str(line.trim());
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
        let install_sort_key = date_sort_key(&install_date);
        let required_by = parse_pkg_list(fields.get("Required By").map(String::as_str));
        let optional_for = parse_pkg_list(fields.get("Optional For").map(String::as_str));
        let source = if foreign.contains(&name) {
            Source::Aur
        } else {
            Source::Native
        };
        let bucket = *buckets.get(&name).unwrap_or(&Bucket::Infra);
        out.push(Package {
            display_name: name.clone(),
            name,
            version,
            description,
            size_bytes,
            install_date,
            install_sort_key,
            required_by,
            optional_for,
            source,
            bucket,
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

pub fn parse_size_bytes(raw: &str) -> u64 {
    let cleaned = raw.replace('\u{00a0}', " ");
    let mut parts = cleaned.split_whitespace();
    let num_str = parts.next().unwrap_or("0").replace(',', "");
    let value: f64 = num_str.parse().unwrap_or(0.0);
    let unit = parts.next().unwrap_or("B").to_ascii_lowercase();
    let mult: f64 = match unit.as_str() {
        "b" => 1.0,
        "k" | "kb" => 1_000.0,
        "kib" => 1024.0,
        "m" | "mb" => 1_000_000.0,
        "mib" => 1024.0 * 1024.0,
        "g" | "gb" => 1_000_000_000.0,
        "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" => 1_000_000_000_000.0,
        "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => 1.0,
    };
    (value * mult).max(0.0) as u64
}

pub fn format_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

fn date_sort_key(raw: &str) -> String {
    // Expected with LC_ALL=C: "Tue 29 Dec 2026 10:15:23 PM IST"
    let toks: Vec<&str> = raw.split_whitespace().collect();
    if toks.len() < 5 {
        return String::new();
    }
    let day: u32 = toks[1].parse().unwrap_or(0);
    let month = match toks[2] {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => 0,
    };
    let year: u32 = toks[3].parse().unwrap_or(0);
    let mut hms = toks[4].split(':');
    let mut hour: u32 = hms.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let min: u32 = hms.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let sec: u32 = hms.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    if let Some(ampm) = toks.get(5) {
        if *ampm == "PM" && hour < 12 {
            hour += 12;
        } else if *ampm == "AM" && hour == 12 {
            hour = 0;
        }
    }
    if year == 0 || month == 0 {
        return String::new();
    }
    format!("{year:04}{month:02}{day:02}{hour:02}{min:02}{sec:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sizes() {
        assert_eq!(parse_size_bytes("512 B"), 512);
        assert_eq!(parse_size_bytes("10.0 KiB"), 10240);
        assert_eq!(parse_size_bytes("2.5 MiB"), 2_621_440);
        assert_eq!(parse_size_bytes("1.0 GiB"), 1_073_741_824);
        assert_eq!(parse_size_bytes("100.0 MB"), 100_000_000);
    }

    #[test]
    fn classifies_buckets_with_gui_precedence() {
        let ql = "\
firefox /usr/bin/firefox
firefox /usr/share/applications/firefox.desktop
ripgrep /usr/bin/rg
ttf-dejavu /usr/share/fonts/TTF/DejaVuSans.ttf
";
        let map = classify_from_ql(ql);
        assert_eq!(map.get("firefox"), Some(&Bucket::Gui));
        assert_eq!(map.get("ripgrep"), Some(&Bucket::Cli));
        assert_eq!(map.get("ttf-dejavu"), Some(&Bucket::Infra));
    }

    #[test]
    fn parses_pacman_qi_block() {
        let raw = "\
Name            : goose-desktop-bin
Version         : 1.50.0-1
Description     : Desktop app for Goose
Installed Size  : 952.85 MiB
Required By     : None
Optional For    : pkg-a  pkg-b
Install Date    : Tue 29 Dec 2026 10:15:23 PM IST
";
        let mut foreign = HashSet::new();
        foreign.insert("goose-desktop-bin".to_string());
        let mut buckets = HashMap::new();
        buckets.insert("goose-desktop-bin".to_string(), Bucket::Gui);

        let pkgs = parse_pacman_qi(raw, &foreign, &buckets);
        assert_eq!(pkgs.len(), 1);
        let p = &pkgs[0];
        assert_eq!(p.source, Source::Aur);
        assert_eq!(p.bucket, Bucket::Gui);
        assert_eq!(p.optional_for, vec!["pkg-a", "pkg-b"]);
        assert!(p.required_by.is_empty());
        assert_eq!(p.install_sort_key, "20261229221523");
    }
}
