use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use clap::{Parser, Subcommand, ValueEnum};
use serde::Serialize;

use crate::config::Config;
use crate::model::{
    build_remove_commands, format_age, format_size, parse_size_bytes_strict, sanitize_terminal,
    Bucket, Package, Source, TrashitError,
};
use crate::scanners::{self, ScanReport};
use crate::state::State;
use crate::usage;

#[derive(Debug, Parser)]
#[command(
    name = "trashit",
    version,
    about = "Inspect and clean installed packages across package managers"
)]
pub struct Cli {
    /// Override UI theme (obsidian, amber, nord, catppuccin, mono)
    #[arg(long, global = true)]
    pub theme: Option<String>,

    /// Disable reading shell history files for usage heuristics
    #[arg(long, global = true)]
    pub no_history: bool,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Scan installed packages and print filtered results
    Scan(ScanArgs),
    /// Export package manifest to stdout or a file
    Export(ExportArgs),
    /// Show status of all supported package sources
    Sources,
    /// Manage configuration file
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Run environment diagnostics
    Doctor,
    /// Print safe shell-escaped removal command(s) for installed packages
    RemoveCmd {
        /// Package names or source:name identifiers
        #[arg(required = true)]
        pkgs: Vec<String>,
    },
}

#[derive(Debug, Parser)]
pub struct ScanArgs {
    /// Filter by classification bucket
    #[arg(long, value_enum, default_value_t = BucketArg::All)]
    pub bucket: BucketArg,

    /// Filter by source name (native, aur, flatpak, cargo, pipx, npm, appimage)
    #[arg(long)]
    pub source: Option<SourceArg>,

    /// Sort order
    #[arg(long, value_enum, default_value_t = SortArg::Size)]
    pub sort: SortArg,

    /// Minimum package size (e.g. 50MiB, 1GiB, 500KB)
    #[arg(long = "min-size")]
    pub min_size: Option<String>,

    /// Limit output to first N results
    #[arg(long)]
    pub top: Option<usize>,

    /// Show only packages with zero shell history hits
    #[arg(long = "stale-only")]
    pub stale_only: bool,

    /// Output format
    #[arg(long, value_enum, default_value_t = ScanFormat::Table)]
    pub format: ScanFormat,
}

#[derive(Debug, Parser)]
pub struct ExportArgs {
    /// Output file path (defaults to stdout)
    #[arg(short, long)]
    pub output: Option<PathBuf>,

    /// Export format
    #[arg(long, value_enum, default_value_t = ExportFormat::Toml)]
    pub format: ExportFormat,

    /// Include only pinned packages
    #[arg(long = "pinned-only")]
    pub pinned_only: bool,
}

#[derive(Debug, Subcommand)]
pub enum ConfigAction {
    /// Write default config.toml if missing
    Init,
    /// Print config.toml path
    Path,
    /// Print effective configuration
    Show,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum BucketArg {
    All,
    Gui,
    Cli,
    Infra,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SourceArg {
    Native,
    Aur,
    Flatpak,
    Cargo,
    Pipx,
    Npm,
    Appimage,
}

impl From<SourceArg> for Source {
    fn from(arg: SourceArg) -> Self {
        match arg {
            SourceArg::Native => Source::Native,
            SourceArg::Aur => Source::Aur,
            SourceArg::Flatpak => Source::Flatpak,
            SourceArg::Cargo => Source::Cargo,
            SourceArg::Pipx => Source::Pipx,
            SourceArg::Npm => Source::Npm,
            SourceArg::Appimage => Source::AppImage,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SortArg {
    Size,
    Name,
    Oldest,
    Newest,
    Usage,
    Source,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ScanFormat {
    Table,
    Json,
    Csv,
    Plain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ExportFormat {
    Toml,
    Json,
    Txt,
}

#[derive(Debug, Serialize)]
struct Manifest {
    total_packages: usize,
    total_bytes: u64,
    by_source: BTreeMap<String, Vec<ManifestEntry>>,
}

#[derive(Debug, Serialize)]
struct ManifestEntry {
    name: String,
    version: String,
    source: Source,
    bucket: Bucket,
    size_bytes: u64,
    pinned: bool,
    remove_cmd_arg: String,
}

const VALID_THEMES: &[&str] = &["obsidian", "amber", "nord", "catppuccin", "mono"];

pub fn load_effective_config(cli: &Cli) -> Result<Config, TrashitError> {
    let mut cfg = Config::load()?;
    if let Some(theme) = &cli.theme {
        let normalized = theme.trim().to_ascii_lowercase();
        if !VALID_THEMES.contains(&normalized.as_str()) {
            eprintln!(
                "warning: unknown theme '{}'; expected one of: {}",
                sanitize_terminal(theme),
                VALID_THEMES.join(", ")
            );
        }
        cfg.theme = theme.clone();
    }
    if cli.no_history {
        cfg.track_shell_history = false;
    }
    Ok(cfg)
}

pub fn run_scan(config: &Config, state: &State) -> ScanReport {
    let usage_map = usage::collect_usage(config.track_shell_history, &config.custom_history_paths);
    scanners::scan_enabled(config, state, &usage_map)
}

pub fn handle_scan(args: &ScanArgs, config: &Config, state: &State) -> Result<(), TrashitError> {
    let min_bytes = parse_min_size_arg(args.min_size.as_deref())?;
    if args.stale_only && !config.track_shell_history {
        eprintln!(
            "warning: --stale-only used with history tracking disabled; all packages report 0 hits"
        );
    }

    let report = run_scan(config, state);
    if report.truncated {
        if let Some(cap) = config.max_scan_entries {
            eprintln!(
                "note: scan capped at max_scan_entries={cap} ({} total found); filters apply to capped results",
                report.untruncated_count
            );
        }
    }
    let filtered = filter_and_sort_with_min(&report.packages, args, min_bytes);
    let now = now_epoch();

    match args.format {
        ScanFormat::Table => write_stdout_safe(&format_scan_table(&filtered, now)),
        ScanFormat::Json => {
            let json = serde_json::to_string_pretty(&filtered)
                .map_err(|e| TrashitError::Scan(format!("json serialize failed: {e}")))?;
            write_stdout_safe(&format!("{json}\n"))
        }
        ScanFormat::Csv => write_stdout_safe(&format_scan_csv(&filtered)),
        ScanFormat::Plain => {
            let mut out = String::new();
            for pkg in &filtered {
                out.push_str(&format!(
                    "{}\t{}\t{}\t{}\n",
                    pkg.source.label(),
                    sanitize_terminal(&pkg.name),
                    pkg.size_bytes,
                    pkg.usage.hits
                ));
            }
            write_stdout_safe(&out)
        }
    }
}

pub fn handle_export(
    args: &ExportArgs,
    config: &Config,
    state: &State,
) -> Result<(), TrashitError> {
    let report = run_scan(config, state);
    let pkgs: Vec<&Package> = report
        .packages
        .iter()
        .filter(|p| !args.pinned_only || p.pinned)
        .collect();

    let content = serialize_manifest(&pkgs, args.format)?;

    if let Some(path) = &args.output {
        atomic_write_file(path, &content)?;
    } else {
        write_stdout_safe(&content)?;
    }
    Ok(())
}

pub(crate) fn serialize_manifest(
    pkgs: &[&Package],
    format: ExportFormat,
) -> Result<String, TrashitError> {
    match format {
        ExportFormat::Toml => {
            let manifest = build_manifest(pkgs);
            Ok(toml::to_string_pretty(&manifest)?)
        }
        ExportFormat::Json => {
            let manifest = build_manifest(pkgs);
            serde_json::to_string_pretty(&manifest)
                .map(|s| format!("{s}\n"))
                .map_err(|e| TrashitError::Scan(format!("json serialize failed: {e}")))
        }
        ExportFormat::Txt => {
            let mut s = pkgs
                .iter()
                .map(|p| sanitize_terminal(&p.id()))
                .collect::<Vec<_>>()
                .join("\n");
            if !pkgs.is_empty() {
                s.push('\n');
            }
            Ok(s)
        }
    }
}

pub fn handle_sources(config: &Config, state: &State) -> Result<(), TrashitError> {
    let report = run_scan(config, state);
    let mut out = String::new();
    out.push_str(&format!(
        "{:<10} {:<10} {:>8} {:>12}  ERROR\n",
        "SOURCE", "AVAILABLE", "COUNT", "SIZE"
    ));
    let mut status_count = 0usize;
    let mut status_bytes = 0u64;
    for st in &report.source_statuses {
        let avail = if st.available { "yes" } else { "no" };
        let err = st
            .error
            .as_deref()
            .map(sanitize_terminal)
            .unwrap_or_else(|| "-".to_string());
        status_count = status_count.saturating_add(st.count);
        status_bytes = status_bytes.saturating_add(st.total_bytes);
        out.push_str(&format!(
            "{:<10} {:<10} {:>8} {:>12}  {}\n",
            st.source.label(),
            avail,
            st.count,
            format_size(st.total_bytes),
            err
        ));
    }
    out.push_str(&format!(
        "\nTotal: {} packages, {}\n",
        status_count,
        format_size(status_bytes)
    ));
    if let Some(cap) = config.max_scan_entries {
        if report.packages.len() < status_count {
            out.push_str(&format!(
                "Note: displayed scan list capped at max_scan_entries={cap}\n"
            ));
        }
    }
    write_stdout_safe(&out)
}

pub fn handle_config(action: &ConfigAction, cli: &Cli) -> Result<(), TrashitError> {
    match action {
        ConfigAction::Init => {
            let path = Config::save_default_if_missing()?;
            write_stdout_safe(&format!("{}\n", sanitize_terminal(&path.to_string_lossy())))
        }
        ConfigAction::Path => write_stdout_safe(&format!(
            "{}\n",
            sanitize_terminal(&Config::path().to_string_lossy())
        )),
        ConfigAction::Show => {
            let cfg = load_effective_config(cli)?;
            let serialized = toml::to_string_pretty(&cfg)?;
            write_stdout_safe(&serialized)
        }
    }
}

pub fn handle_doctor(config_res: Result<&Config, &str>) -> Result<(), TrashitError> {
    let mut out = String::new();
    out.push_str("trashit doctor\n");
    out.push_str("--------------\n");

    out.push_str("\nPackage managers:\n");
    for bin in ["pacman", "flatpak", "cargo", "pipx", "npm"] {
        let status = if scanners::command_exists(bin) {
            "found"
        } else {
            "missing"
        };
        out.push_str(&format!("  {bin:<10} {status}\n"));
    }

    out.push_str("\nClipboard tools:\n");
    for bin in ["wl-copy", "xclip"] {
        let status = if scanners::command_exists(bin) {
            "found"
        } else {
            "missing"
        };
        out.push_str(&format!("  {bin:<10} {status}\n"));
    }

    let custom_paths: &[String] = match config_res {
        Ok(cfg) => &cfg.custom_history_paths,
        Err(_) => &[],
    };
    out.push_str("\nShell history files:\n");
    for path in usage::candidate_history_paths(custom_paths) {
        let status = match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => {
                if path.exists() {
                    match fs::metadata(&path) {
                        Ok(target) => format!("symlink ({})", format_size(target.len())),
                        Err(_) => "symlink (unreadable target)".to_string(),
                    }
                } else {
                    "broken symlink".to_string()
                }
            }
            Ok(meta) => format!("found ({})", format_size(meta.len())),
            Err(err) if err.kind() == io::ErrorKind::NotFound => "missing".to_string(),
            Err(_) => "unreadable".to_string(),
        };
        out.push_str(&format!(
            "  {:<42} {}\n",
            sanitize_terminal(&path.to_string_lossy()),
            status
        ));
    }

    let cfg_path = Config::path();
    let state_path = State::path();
    let cfg_status = match config_res {
        Ok(_) if cfg_path.exists() => "exists".to_string(),
        Ok(_) => "default (not created)".to_string(),
        Err(err) => format!("parse/load error: {}", sanitize_terminal(err)),
    };
    out.push_str("\nPaths:\n");
    out.push_str(&format!(
        "  {:<10} {} ({})\n",
        "config",
        sanitize_terminal(&cfg_path.to_string_lossy()),
        cfg_status
    ));
    out.push_str(&format!(
        "  {:<10} {} ({})\n",
        "state",
        sanitize_terminal(&state_path.to_string_lossy()),
        if state_path.exists() {
            "exists"
        } else {
            "empty (not created)"
        }
    ));
    write_stdout_safe(&out)
}

pub fn handle_remove_cmd(
    pkgs: &[String],
    config: &Config,
    state: &State,
) -> Result<(), TrashitError> {
    let report = run_scan(config, state);
    let mut matched: Vec<&Package> = Vec::new();
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();
    let mut missing: Vec<String> = Vec::new();

    for query in pkgs {
        let exact: Vec<&Package> = report
            .packages
            .iter()
            .filter(|p| p.id() == *query)
            .collect();
        let found: Vec<&Package> = if !exact.is_empty() {
            exact
        } else {
            report
                .packages
                .iter()
                .filter(|p| p.name == *query)
                .collect()
        };

        if found.is_empty() {
            missing.push(sanitize_terminal(query));
        } else if found.len() > 1 {
            let candidates = found
                .iter()
                .map(|p| sanitize_terminal(&p.id()))
                .collect::<Vec<_>>()
                .join(", ");
            return Err(TrashitError::Scan(format!(
                "ambiguous package '{}'; specify one of: {candidates}",
                sanitize_terminal(query)
            )));
        } else {
            let pkg = found[0];
            if seen_ids.insert(pkg.id()) {
                matched.push(pkg);
            }
        }
    }

    if !missing.is_empty() {
        return Err(TrashitError::Scan(format!(
            "package(s) not found in scan: {}",
            missing.join(", ")
        )));
    }

    let cmds = build_remove_commands(&matched);
    let mut out = String::new();
    for cmd in cmds {
        out.push_str(&sanitize_terminal(&cmd));
        out.push('\n');
    }
    write_stdout_safe(&out)
}

fn build_manifest(pkgs: &[&Package]) -> Manifest {
    let mut by_source: BTreeMap<String, Vec<ManifestEntry>> = BTreeMap::new();
    let mut total_bytes = 0u64;

    for pkg in pkgs {
        total_bytes = total_bytes.saturating_add(pkg.size_bytes);
        by_source
            .entry(pkg.source.label().to_string())
            .or_default()
            .push(ManifestEntry {
                name: pkg.name.clone(),
                version: pkg.version.clone(),
                source: pkg.source,
                bucket: pkg.bucket,
                size_bytes: pkg.size_bytes,
                pinned: pkg.pinned,
                remove_cmd_arg: pkg.effective_remove_arg().to_string(),
            });
    }

    Manifest {
        total_packages: pkgs.len(),
        total_bytes,
        by_source,
    }
}

fn parse_min_size_arg(raw: Option<&str>) -> Result<u64, TrashitError> {
    let Some(s) = raw else {
        return Ok(0);
    };
    parse_size_bytes_strict(s).ok_or_else(|| {
        TrashitError::Scan(format!(
            "invalid --min-size '{}'; expected e.g. 50MiB, 1GiB, 500KB",
            sanitize_terminal(s)
        ))
    })
}

fn write_stdout_safe(text: &str) -> Result<(), TrashitError> {
    let mut stdout = io::stdout().lock();
    match stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(err) => Err(TrashitError::Io(err)),
    }
}

fn atomic_write_file(path: &Path, content: &str) -> Result<(), TrashitError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    fs::create_dir_all(parent)?;

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("export");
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
    let Some(mut file) = file else {
        return Err(TrashitError::Io(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "failed to allocate unique temp file for export",
        )));
    };

    if let Err(err) = file
        .write_all(content.as_bytes())
        .and_then(|()| file.sync_all())
    {
        let _ = fs::remove_file(&tmp_path);
        return Err(TrashitError::Io(err));
    }
    drop(file);

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(TrashitError::Io(err));
    }
    if let Ok(dir) = fs::File::open(parent) {
        let _ = dir.sync_all();
    }
    Ok(())
}

#[cfg(test)]
fn filter_and_sort<'a>(packages: &'a [Package], args: &ScanArgs) -> Vec<&'a Package> {
    let min_bytes = args
        .min_size
        .as_deref()
        .and_then(parse_size_bytes_strict)
        .unwrap_or(0);
    filter_and_sort_with_min(packages, args, min_bytes)
}

fn filter_and_sort_with_min<'a>(
    packages: &'a [Package],
    args: &ScanArgs,
    min_bytes: u64,
) -> Vec<&'a Package> {
    let source_filter: Option<Source> = args.source.map(Into::into);

    let mut out: Vec<&Package> = packages
        .iter()
        .filter(|pkg| match args.bucket {
            BucketArg::All => true,
            BucketArg::Gui => pkg.bucket == Bucket::Gui,
            BucketArg::Cli => pkg.bucket == Bucket::Cli,
            BucketArg::Infra => pkg.bucket == Bucket::Infra,
        })
        .filter(|pkg| source_filter.is_none_or(|s| pkg.source == s))
        .filter(|pkg| pkg.size_bytes >= min_bytes)
        .filter(|pkg| !args.stale_only || pkg.usage.hits == 0)
        .collect();

    match args.sort {
        SortArg::Size => out.sort_by(|a, b| {
            b.size_bytes
                .cmp(&a.size_bytes)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.source.cmp(&b.source))
        }),
        SortArg::Name => out.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.source.cmp(&b.source))
        }),
        SortArg::Oldest => out.sort_by(|a, b| {
            let ea = a.install_epoch.unwrap_or(u64::MAX);
            let eb = b.install_epoch.unwrap_or(u64::MAX);
            ea.cmp(&eb)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.source.cmp(&b.source))
        }),
        SortArg::Newest => out.sort_by(|a, b| {
            let ea = a.install_epoch.unwrap_or(0);
            let eb = b.install_epoch.unwrap_or(0);
            eb.cmp(&ea)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.source.cmp(&b.source))
        }),
        SortArg::Usage => out.sort_by(|a, b| {
            a.usage
                .hits
                .cmp(&b.usage.hits)
                .then_with(|| b.size_bytes.cmp(&a.size_bytes))
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.source.cmp(&b.source))
        }),
        SortArg::Source => out.sort_by(|a, b| {
            a.source
                .cmp(&b.source)
                .then_with(|| b.size_bytes.cmp(&a.size_bytes))
                .then_with(|| a.name.cmp(&b.name))
        }),
    }

    if let Some(top) = args.top {
        out.truncate(top);
    }
    out
}

fn char_display_width(ch: char) -> usize {
    let cp = ch as u32;
    if (0x1100..=0x115F).contains(&cp)
        || (0x2E80..=0xA4CF).contains(&cp)
        || (0xAC00..=0xD7A3).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
        || (0xFE10..=0xFE19).contains(&cp)
        || (0xFE30..=0xFE6F).contains(&cp)
        || (0xFF00..=0xFF60).contains(&cp)
        || (0xFFE0..=0xFFE6).contains(&cp)
        || (0x20000..=0x2FFFD).contains(&cp)
        || (0x30000..=0x3FFFD).contains(&cp)
    {
        2
    } else {
        1
    }
}

fn display_width(s: &str) -> usize {
    s.chars().map(char_display_width).sum()
}

fn truncate_and_pad(s: &str, max_width: usize) -> String {
    let w = display_width(s);
    if w <= max_width {
        return format!("{s}{}", " ".repeat(max_width - w));
    }
    let target = max_width.saturating_sub(3);
    let mut out = String::new();
    let mut cur = 0usize;
    for ch in s.chars() {
        let cw = char_display_width(ch);
        if cur + cw > target {
            break;
        }
        out.push(ch);
        cur += cw;
    }
    out.push_str("...");
    let final_w = cur + 3;
    if final_w < max_width {
        out.push_str(&" ".repeat(max_width - final_w));
    }
    out
}

fn format_scan_table(packages: &[&Package], now_epoch: u64) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "{:<8} {:<5} {:<30} {:>10} {:>7} {:>6}  VERSION\n",
        "SOURCE", "BKT", "NAME", "SIZE", "AGE", "HITS"
    ));
    for pkg in packages {
        let clean_name = sanitize_terminal(&pkg.name);
        let name = truncate_and_pad(&clean_name, 30);
        out.push_str(&format!(
            "{:<8} {:<5} {} {:>10} {:>7} {:>6}  {}\n",
            pkg.source.label(),
            pkg.bucket.label(),
            name,
            format_size(pkg.size_bytes),
            format_age(pkg.install_epoch, now_epoch),
            pkg.usage.hits,
            sanitize_terminal(&pkg.version)
        ));
    }
    out
}

fn format_scan_csv(packages: &[&Package]) -> String {
    let mut out = String::from("source,bucket,name,version,size_bytes,install_date,hits,pinned\n");
    for pkg in packages {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{}\n",
            csv_escape(pkg.source.label()),
            csv_escape(pkg.bucket.label()),
            csv_escape(&pkg.name),
            csv_escape(&pkg.version),
            pkg.size_bytes,
            csv_escape(&pkg.install_date),
            pkg.usage.hits,
            pkg.pinned
        ));
    }
    out
}

fn csv_escape(field: &str) -> String {
    let neutralized = if field.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{field}")
    } else {
        field.to_string()
    };
    if neutralized.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", neutralized.replace('"', "\"\""))
    } else {
        neutralized
    }
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::UsageStats;

    fn pkg(name: &str, source: Source, bucket: Bucket, size_bytes: u64, hits: u64) -> Package {
        Package {
            name: name.to_string(),
            display_name: name.to_string(),
            version: "1.0.0".to_string(),
            description: String::new(),
            size_bytes,
            install_date: String::new(),
            install_epoch: Some(1_700_000_000),
            required_by: Vec::new(),
            optional_for: Vec::new(),
            binary_names: Vec::new(),
            source,
            bucket,
            usage: UsageStats {
                hits,
                last_seen: None,
            },
            pinned: false,
            remove_cmd_arg: name.to_string(),
        }
    }

    #[test]
    fn parses_cli_subcommands_and_globals() {
        let cli = Cli::try_parse_from([
            "trashit",
            "--theme",
            "nord",
            "--no-history",
            "scan",
            "--bucket",
            "cli",
            "--min-size",
            "10MiB",
            "--stale-only",
            "--top",
            "5",
            "--format",
            "json",
        ])
        .expect("parse scan");
        assert_eq!(cli.theme.as_deref(), Some("nord"));
        assert!(cli.no_history);
        match cli.command {
            Some(Command::Scan(args)) => {
                assert_eq!(args.bucket, BucketArg::Cli);
                assert!(args.stale_only);
                assert_eq!(args.top, Some(5));
                assert_eq!(args.format, ScanFormat::Json);
            }
            _ => panic!("expected scan command"),
        }
    }

    #[test]
    fn filters_and_sorts_packages() {
        let pkgs = vec![
            pkg("zeta", Source::Native, Bucket::Cli, 1024, 5),
            pkg("alpha", Source::Cargo, Bucket::Cli, 4096, 0),
            pkg("firefox", Source::Flatpak, Bucket::Gui, 8192, 0),
        ];
        let args = ScanArgs {
            bucket: BucketArg::Cli,
            source: None,
            sort: SortArg::Size,
            min_size: Some("2 KiB".to_string()),
            top: None,
            stale_only: true,
            format: ScanFormat::Table,
        };
        let filtered = filter_and_sort(&pkgs, &args);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "alpha");
    }

    #[test]
    fn escapes_csv_fields() {
        assert_eq!(csv_escape("plain"), "plain");
        assert_eq!(csv_escape("a,b"), "\"a,b\"");
        assert_eq!(csv_escape("a\"b"), "\"a\"\"b\"");
        assert_eq!(csv_escape("=SUM(A1)"), "'=SUM(A1)");
        assert_eq!(csv_escape("+cmd"), "'+cmd");
        assert_eq!(csv_escape("-1+1"), "'-1+1");
        assert_eq!(csv_escape("@foo"), "'@foo");
    }

    #[test]
    fn rejects_invalid_min_size() {
        assert_eq!(parse_min_size_arg(None).unwrap(), 0);
        assert_eq!(parse_min_size_arg(Some("50MiB")).unwrap(), 50 * 1024 * 1024);
        assert!(parse_min_size_arg(Some("not-a-size")).is_err());
    }
}
