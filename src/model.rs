use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Native,
    Aur,
    Flatpak,
    Cargo,
    Pipx,
    Npm,
    AppImage,
}

impl Source {
    pub const ALL: [Source; 7] = [
        Source::Native,
        Source::Aur,
        Source::Flatpak,
        Source::Cargo,
        Source::Pipx,
        Source::Npm,
        Source::AppImage,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Source::Native => "native",
            Source::Aur => "aur",
            Source::Flatpak => "flatpak",
            Source::Cargo => "cargo",
            Source::Pipx => "pipx",
            Source::Npm => "npm",
            Source::AppImage => "appimage",
        }
    }

    #[allow(dead_code)]
    pub fn color_tag(self) -> &'static str {
        match self {
            Source::Native => "cyan",
            Source::Aur => "yellow",
            Source::Flatpak => "blue",
            Source::Cargo => "magenta",
            Source::Pipx => "green",
            Source::Npm => "red",
            Source::AppImage => "gray",
        }
    }

    pub fn config_key(self) -> &'static str {
        self.label()
    }
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Bucket {
    Gui,
    Cli,
    Infra,
}

impl Bucket {
    #[allow(dead_code)]
    pub const ALL: [Bucket; 3] = [Bucket::Gui, Bucket::Cli, Bucket::Infra];

    pub fn label(self) -> &'static str {
        match self {
            Bucket::Gui => "GUI",
            Bucket::Cli => "CLI",
            Bucket::Infra => "Infra",
        }
    }
}

impl fmt::Display for Bucket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageStats {
    pub hits: u64,
    pub last_seen: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    pub name: String,
    pub display_name: String,
    pub version: String,
    pub description: String,
    pub size_bytes: u64,
    pub install_date: String,
    pub install_epoch: Option<u64>,
    pub required_by: Vec<String>,
    pub optional_for: Vec<String>,
    pub binary_names: Vec<String>,
    pub source: Source,
    pub bucket: Bucket,
    #[serde(default)]
    pub pinned: bool,
    pub remove_cmd_arg: String,
    #[serde(default)]
    pub usage: UsageStats,
}

impl Package {
    pub fn has_dependents(&self) -> bool {
        !self.required_by.is_empty()
    }

    pub fn id(&self) -> String {
        format!("{}:{}", self.source.label(), self.name)
    }

    pub fn effective_remove_arg(&self) -> &str {
        if self.remove_cmd_arg.is_empty() {
            &self.name
        } else {
            &self.remove_cmd_arg
        }
    }
}

#[derive(Debug, Error)]
pub enum TrashitError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("config parse error: {0}")]
    ConfigParse(#[from] toml::de::Error),

    #[error("config serialize error: {0}")]
    ConfigSerialize(#[from] toml::ser::Error),

    #[error("command `{command}` failed: {reason}")]
    CommandFailed { command: String, reason: String },

    #[error("scan error: {0}")]
    Scan(String),

    #[error("state error: {0}")]
    State(String),
}

pub trait Scanner: Send + Sync {
    fn source(&self) -> Source;
    fn is_available(&self) -> bool;
    fn scan(&self) -> Result<Vec<Package>, TrashitError>;
}

pub fn has_control_chars(s: &str) -> bool {
    s.chars().any(char::is_control)
}

/// Strip ANSI escape sequences (CSI/OSC/ESC) and neutralize control characters for safe terminal output.
pub fn sanitize_terminal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    // CSI sequence ends at byte in 0x40..=0x7e
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    // OSC sequence ends at BEL (\x07) or ST (\x1b\\)
                    let mut prev_esc = false;
                    for c in chars.by_ref() {
                        if c == '\x07' || (prev_esc && c == '\\') {
                            break;
                        }
                        prev_esc = c == '\x1b';
                    }
                }
                Some(_) => {
                    // Two-byte escape sequence
                    chars.next();
                }
                None => {}
            }
            continue;
        }
        match ch {
            '\r' | '\n' | '\t' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

pub fn parse_size_bytes(raw: &str) -> u64 {
    parse_size_bytes_strict(raw).unwrap_or(0)
}

pub fn parse_size_bytes_strict(raw: &str) -> Option<u64> {
    let cleaned = raw.replace('\u{00a0}', " ");
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }

    let split_idx = trimmed
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',' || c == '+' || c == '-'))
        .unwrap_or(trimmed.len());
    let num_str = trimmed[..split_idx].trim().replace(',', "");
    if num_str.is_empty() {
        return None;
    }
    let value: f64 = num_str.parse::<f64>().ok()?;
    if !value.is_finite() || value < 0.0 {
        return None;
    }

    let unit = trimmed[split_idx..].trim().to_ascii_lowercase();
    let mult: f64 = match unit.as_str() {
        "" | "b" | "bytes" => 1.0,
        "k" | "kb" => 1_000.0,
        "kib" => 1024.0,
        "m" | "mb" => 1_000_000.0,
        "mib" => 1024.0 * 1024.0,
        "g" | "gb" => 1_000_000_000.0,
        "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" => 1_000_000_000_000.0,
        "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    let result = value * mult;
    if !result.is_finite() {
        return None;
    }
    Some(result.max(0.0) as u64)
}

pub fn format_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    const TIB: f64 = GIB * 1024.0;
    let b = bytes as f64;
    if b >= TIB || (b / GIB) >= 1023.995 {
        format!("{:.2} TiB", b / TIB)
    } else if b >= GIB || (b / MIB) >= 1023.95 {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB || (b / KIB) >= 1023.5 {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_age(epoch: Option<u64>, now_epoch: u64) -> String {
    let Some(ts) = epoch else {
        return "unknown".to_string();
    };
    if ts == 0 {
        return "unknown".to_string();
    }
    if ts > now_epoch {
        return "today".to_string();
    }
    let diff = now_epoch - ts;
    const DAY: u64 = 86_400;
    if diff < DAY {
        "today".to_string()
    } else if diff < 14 * DAY {
        format!("{}d", diff / DAY)
    } else if diff < 60 * DAY {
        format!("{}w", diff / (7 * DAY))
    } else if diff < 365 * DAY {
        format!("{}mo", (diff / (30 * DAY)).min(11))
    } else {
        format!("{}y", diff / (365 * DAY))
    }
}

/// POSIX shell-safe escaping using single quotes when any non-safe character is present.
pub fn shell_escape_arg(arg: &str) -> String {
    if arg.is_empty() {
        return "''".to_string();
    }
    let is_safe = arg
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_./:+@=".contains(&b));
    if is_safe {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('\'');
    for ch in arg.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

fn is_safe_remove_arg(arg: &str) -> bool {
    !arg.is_empty() && !arg.starts_with('-') && !has_control_chars(arg)
}

/// Returns structured argv lists suitable for direct `Command::new` execution without a shell.
/// Skips empty args, leading `-` args (option smuggling), and args containing control characters.
pub fn build_remove_argvs(packages: &[&Package]) -> Vec<Vec<String>> {
    let mut by_group: BTreeMap<Source, Vec<String>> = BTreeMap::new();
    for pkg in packages {
        let raw_arg = pkg.effective_remove_arg();
        if !is_safe_remove_arg(raw_arg) {
            continue;
        }
        let group = match pkg.source {
            Source::Aur => Source::Native,
            other => other,
        };
        by_group.entry(group).or_default().push(raw_arg.to_string());
    }

    for args in by_group.values_mut() {
        args.sort();
        args.dedup();
    }

    let mut argvs = Vec::new();
    if let Some(args) = by_group.get(&Source::Native) {
        let mut v = vec!["sudo", "pacman", "-Rns", "--"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>();
        v.extend(args.iter().cloned());
        argvs.push(v);
    }
    if let Some(args) = by_group.get(&Source::Flatpak) {
        let mut v = vec!["flatpak", "uninstall", "--"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>();
        v.extend(args.iter().cloned());
        argvs.push(v);
    }
    if let Some(args) = by_group.get(&Source::Cargo) {
        let mut v = vec!["cargo", "uninstall", "--"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>();
        v.extend(args.iter().cloned());
        argvs.push(v);
    }
    if let Some(args) = by_group.get(&Source::Pipx) {
        for arg in args {
            argvs.push(vec![
                "pipx".to_string(),
                "uninstall".to_string(),
                "--".to_string(),
                arg.clone(),
            ]);
        }
    }
    if let Some(args) = by_group.get(&Source::Npm) {
        let mut v = vec!["npm", "uninstall", "-g", "--"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>();
        v.extend(args.iter().cloned());
        argvs.push(v);
    }
    if let Some(args) = by_group.get(&Source::AppImage) {
        let mut v = vec!["rm", "--"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>();
        v.extend(args.iter().cloned());
        argvs.push(v);
    }
    argvs
}

pub fn build_remove_commands(packages: &[&Package]) -> Vec<String> {
    build_remove_argvs(packages)
        .into_iter()
        .map(|argv| {
            argv.into_iter()
                .map(|a| shell_escape_arg(&a))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_pkg(name: &str, source: Source, remove_cmd_arg: &str) -> Package {
        Package {
            name: name.to_string(),
            display_name: name.to_string(),
            version: "1.0.0".to_string(),
            description: String::new(),
            size_bytes: 1024,
            install_date: String::new(),
            install_epoch: None,
            required_by: Vec::new(),
            optional_for: Vec::new(),
            binary_names: Vec::new(),
            source,
            bucket: Bucket::Cli,
            usage: UsageStats::default(),
            pinned: false,
            remove_cmd_arg: remove_cmd_arg.to_string(),
        }
    }

    #[test]
    fn parses_sizes() {
        assert_eq!(parse_size_bytes("512 B"), 512);
        assert_eq!(parse_size_bytes("10.0 KiB"), 10_240);
        assert_eq!(parse_size_bytes("2.5 MiB"), 2_621_440);
        assert_eq!(parse_size_bytes("50MiB"), 52_428_800);
        assert_eq!(parse_size_bytes("1.0 GiB"), 1_073_741_824);
        assert_eq!(parse_size_bytes("100.0 MB"), 100_000_000);
        assert_eq!(parse_size_bytes("1,024\u{00a0}B"), 1024);
        assert_eq!(parse_size_bytes("-5 MiB"), 0);
        assert_eq!(parse_size_bytes("not-a-size"), 0);
        assert_eq!(parse_size_bytes_strict("50MiB"), Some(52_428_800));
        assert_eq!(parse_size_bytes_strict("bad"), None);
        assert_eq!(parse_size_bytes_strict("10 XiB"), None);
    }

    #[test]
    fn sanitizes_terminal_escape_sequences() {
        assert_eq!(
            sanitize_terminal("ok\x1b[31mred\x1b[0m\x1b]52;c;abcd\x07\r\nend"),
            "okred  end"
        );
        assert!(has_control_chars("bad\x00name"));
        assert!(has_control_chars("bad\x1b[2J"));
        assert!(!has_control_chars("good-pkg_1.0"));
    }

    #[test]
    fn formats_sizes_and_ages() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(2048), "2 KiB");
        assert_eq!(format_size(5 * 1024 * 1024), "5.0 MiB");
        assert_eq!(format_size(1024 * 1024 * 1024 - 1), "1.00 GiB");
        assert_eq!(format_age(None, 1000), "unknown");
        assert_eq!(format_age(Some(1000), 1500), "today");
        assert_eq!(format_age(Some(0), 10 * 86_400), "unknown");
        assert_eq!(format_age(Some(100), 100 + 362 * 86_400), "11mo");
        assert_eq!(format_age(Some(100), 100 + 3 * 86_400), "3d");
        assert_eq!(format_age(Some(100), 100 + 21 * 86_400), "3w");
        assert_eq!(format_age(Some(100), 100 + 90 * 86_400), "3mo");
        assert_eq!(format_age(Some(100), 100 + 730 * 86_400), "2y");
    }

    #[test]
    fn shell_escapes_unsafe_args() {
        assert_eq!(shell_escape_arg("ripgrep"), "ripgrep");
        assert_eq!(
            shell_escape_arg("org.mozilla.Firefox"),
            "org.mozilla.Firefox"
        );
        assert_eq!(shell_escape_arg(""), "''");
        assert_eq!(shell_escape_arg("foo; rm -rf /"), "'foo; rm -rf /'");
        assert_eq!(shell_escape_arg("a'b"), "'a'\\''b'");
        assert_eq!(shell_escape_arg("$(whoami)"), "'$(whoami)'");
        assert_eq!(
            shell_escape_arg("/home/u/My App.AppImage"),
            "'/home/u/My App.AppImage'"
        );
    }

    #[test]
    fn builds_grouped_remove_commands() {
        let p1 = sample_pkg("ripgrep", Source::Native, "ripgrep");
        let p2 = sample_pkg("yay-bin", Source::Aur, "yay-bin");
        let p3 = sample_pkg("firefox", Source::Flatpak, "org.mozilla.firefox");
        let p4 = sample_pkg("mytool", Source::AppImage, "/tmp/my tool.AppImage");
        let p5 = sample_pkg("black", Source::Pipx, "black");
        let p_flag = sample_pkg("evil", Source::Native, "--noconfirm");
        let p_ctrl = sample_pkg("ctrl", Source::Native, "pkg\nname");
        let cmds = build_remove_commands(&[&p1, &p2, &p3, &p4, &p5, &p_flag, &p_ctrl]);
        assert_eq!(
            cmds,
            vec![
                "sudo pacman -Rns -- ripgrep yay-bin",
                "flatpak uninstall -- org.mozilla.firefox",
                "pipx uninstall -- black",
                "rm -- '/tmp/my tool.AppImage'",
            ]
        );
    }
}
