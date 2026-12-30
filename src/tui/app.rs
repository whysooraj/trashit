use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ratatui::widgets::TableState;

use crate::config::Config;
use crate::model::{
    build_remove_argvs, build_remove_commands, format_size, Bucket, Package, Source, TrashitError,
};
use crate::state::State;
use crate::tui::theme::{Theme, THEME_NAMES};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    All,
    Gui,
    Cli,
    Infra,
    Pinned,
    Marked,
}

impl Tab {
    pub const ALL: [Tab; 6] = [
        Tab::All,
        Tab::Gui,
        Tab::Cli,
        Tab::Infra,
        Tab::Pinned,
        Tab::Marked,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::All => "All",
            Tab::Gui => "GUI",
            Tab::Cli => "CLI",
            Tab::Infra => "Infra",
            Tab::Pinned => "Pinned",
            Tab::Marked => "Marked",
        }
    }

    pub fn index(self) -> usize {
        match self {
            Tab::All => 0,
            Tab::Gui => 1,
            Tab::Cli => 2,
            Tab::Infra => 3,
            Tab::Pinned => 4,
            Tab::Marked => 5,
        }
    }

    pub fn from_index(idx: usize) -> Self {
        Self::ALL[idx % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    SizeDesc,
    SizeAsc,
    NameAsc,
    DateOldest,
    DateNewest,
    UsageAsc,
    Source,
}

impl SortMode {
    pub const ALL: [SortMode; 7] = [
        SortMode::SizeDesc,
        SortMode::SizeAsc,
        SortMode::NameAsc,
        SortMode::DateOldest,
        SortMode::DateNewest,
        SortMode::UsageAsc,
        SortMode::Source,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SortMode::SizeDesc => "size desc",
            SortMode::SizeAsc => "size asc",
            SortMode::NameAsc => "name asc",
            SortMode::DateOldest => "oldest",
            SortMode::DateNewest => "newest",
            SortMode::UsageAsc => "least used",
            SortMode::Source => "source",
        }
    }

    pub fn from_config_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "size_asc" | "size-asc" => SortMode::SizeAsc,
            "name" | "name_asc" | "name-asc" => SortMode::NameAsc,
            "oldest" | "date_oldest" | "date-oldest" => SortMode::DateOldest,
            "newest" | "date_newest" | "date-newest" => SortMode::DateNewest,
            "usage" | "usage_asc" | "usage-asc" => SortMode::UsageAsc,
            "source" => SortMode::Source,
            _ => SortMode::SizeDesc,
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|s| *s == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let idx = Self::ALL.iter().position(|s| *s == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Toml,
    Json,
    Txt,
}

impl ExportFormat {
    pub const ALL: [ExportFormat; 3] = [ExportFormat::Toml, ExportFormat::Json, ExportFormat::Txt];

    pub fn label(self) -> &'static str {
        match self {
            ExportFormat::Toml => "toml",
            ExportFormat::Json => "json",
            ExportFormat::Txt => "txt",
        }
    }

    pub fn ext(self) -> &'static str {
        self.label()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Modal {
    None,
    Help,
    ThemePicker {
        original_theme: String,
        selected: usize,
    },
    SourceFilter {
        selected: usize,
    },
    Export {
        format_idx: usize,
    },
    RemoveConfirm {
        commands: Vec<String>,
        argvs: Vec<Vec<String>>,
        warnings: Vec<String>,
        pkg_count: usize,
        total_bytes: u64,
    },
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub message: String,
    pub is_error: bool,
    pub expires_at: Instant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TuiOutcome {
    Quit,
    EmitCommand(String),
    ExecuteCommand(Vec<Vec<String>>),
}

pub struct App {
    pub packages: Vec<Package>,
    pub config: Config,
    pub state: State,
    pub theme: Theme,
    pub active_tab: Tab,
    pub sort_mode: SortMode,
    pub source_filters: BTreeMap<Source, bool>,
    pub search_mode: bool,
    pub search_query: String,
    pub marked: BTreeSet<String>,
    pub undo_stack: Vec<BTreeSet<String>>,
    pub selected: usize,
    pub table_state: TableState,
    pub modal: Modal,
    pub toast: Option<Toast>,
    pub should_quit: bool,
    pub outcome: TuiOutcome,
    pub visible_indices: Vec<usize>,
    pub max_visible_bytes: u64,
    pub page_size: usize,
    pub now_epoch: u64,
}

impl App {
    pub fn new(mut packages: Vec<Package>, config: Config, state: State) -> Self {
        let mut source_filters = BTreeMap::new();
        for src in Source::ALL {
            source_filters.insert(src, config.is_source_enabled(src));
        }
        for pkg in &mut packages {
            pkg.pinned = state.is_pinned(&pkg.id());
        }
        let theme = Theme::by_name(&config.theme);
        let sort_mode = SortMode::from_config_str(&config.default_sort);
        let now_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let mut app = Self {
            packages,
            config,
            state,
            theme,
            active_tab: Tab::All,
            sort_mode,
            source_filters,
            search_mode: false,
            search_query: String::new(),
            marked: BTreeSet::new(),
            undo_stack: Vec::new(),
            selected: 0,
            table_state: TableState::default(),
            modal: Modal::None,
            toast: None,
            should_quit: false,
            outcome: TuiOutcome::Quit,
            visible_indices: Vec::new(),
            max_visible_bytes: 0,
            page_size: 15,
            now_epoch,
        };
        app.recompute_visible();
        app
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast = Some(Toast {
            message: msg.into(),
            is_error,
            expires_at: Instant::now() + Duration::from_secs(4),
        });
    }

    pub fn tick_toast(&mut self) {
        if let Some(t) = &self.toast {
            if Instant::now() >= t.expires_at {
                self.toast = None;
            }
        }
    }

    pub fn recompute_visible(&mut self) {
        let query = self.search_query.trim().to_ascii_lowercase();
        let mut indices: Vec<usize> = self
            .packages
            .iter()
            .enumerate()
            .filter(|(_, pkg)| {
                if !self
                    .source_filters
                    .get(&pkg.source)
                    .copied()
                    .unwrap_or(true)
                {
                    return false;
                }
                let tab_ok = match self.active_tab {
                    Tab::All => true,
                    Tab::Gui => pkg.bucket == Bucket::Gui,
                    Tab::Cli => pkg.bucket == Bucket::Cli,
                    Tab::Infra => pkg.bucket == Bucket::Infra,
                    Tab::Pinned => pkg.pinned,
                    Tab::Marked => self.marked.contains(&pkg.id()),
                };
                if !tab_ok {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                pkg.name.to_ascii_lowercase().contains(&query)
                    || pkg.display_name.to_ascii_lowercase().contains(&query)
                    || pkg.description.to_ascii_lowercase().contains(&query)
                    || pkg.source.label().contains(&query)
                    || pkg
                        .binary_names
                        .iter()
                        .any(|b| b.to_ascii_lowercase().contains(&query))
            })
            .map(|(i, _)| i)
            .collect();

        let pkgs = &self.packages;
        indices.sort_by(|&a, &b| {
            let pa = &pkgs[a];
            let pb = &pkgs[b];
            match self.sort_mode {
                SortMode::SizeDesc => pb
                    .size_bytes
                    .cmp(&pa.size_bytes)
                    .then_with(|| pa.name.cmp(&pb.name))
                    .then_with(|| pa.source.cmp(&pb.source)),
                SortMode::SizeAsc => pa
                    .size_bytes
                    .cmp(&pb.size_bytes)
                    .then_with(|| pa.name.cmp(&pb.name))
                    .then_with(|| pa.source.cmp(&pb.source)),
                SortMode::NameAsc => pa
                    .name
                    .to_ascii_lowercase()
                    .cmp(&pb.name.to_ascii_lowercase())
                    .then_with(|| pa.name.cmp(&pb.name))
                    .then_with(|| pa.source.cmp(&pb.source)),
                SortMode::DateOldest => pa
                    .install_epoch
                    .unwrap_or(u64::MAX)
                    .cmp(&pb.install_epoch.unwrap_or(u64::MAX))
                    .then_with(|| pb.size_bytes.cmp(&pa.size_bytes))
                    .then_with(|| pa.name.cmp(&pb.name))
                    .then_with(|| pa.source.cmp(&pb.source)),
                SortMode::DateNewest => pb
                    .install_epoch
                    .unwrap_or(0)
                    .cmp(&pa.install_epoch.unwrap_or(0))
                    .then_with(|| pb.size_bytes.cmp(&pa.size_bytes))
                    .then_with(|| pa.name.cmp(&pb.name))
                    .then_with(|| pa.source.cmp(&pb.source)),
                SortMode::UsageAsc => pa
                    .usage
                    .hits
                    .cmp(&pb.usage.hits)
                    .then_with(|| {
                        pa.usage
                            .last_seen
                            .unwrap_or(0)
                            .cmp(&pb.usage.last_seen.unwrap_or(0))
                    })
                    .then_with(|| pb.size_bytes.cmp(&pa.size_bytes))
                    .then_with(|| pa.name.cmp(&pb.name))
                    .then_with(|| pa.source.cmp(&pb.source)),
                SortMode::Source => pa
                    .source
                    .cmp(&pb.source)
                    .then_with(|| pb.size_bytes.cmp(&pa.size_bytes))
                    .then_with(|| pa.name.cmp(&pb.name)),
            }
        });

        self.max_visible_bytes = indices
            .iter()
            .map(|&i| self.packages[i].size_bytes)
            .max()
            .unwrap_or(0);
        self.visible_indices = indices;

        if self.visible_indices.is_empty() {
            self.selected = 0;
            self.table_state.select(None);
        } else {
            self.selected = self.selected.min(self.visible_indices.len() - 1);
            self.table_state.select(Some(self.selected));
        }
    }

    pub fn selected_package(&self) -> Option<&Package> {
        self.visible_indices
            .get(self.selected)
            .and_then(|&idx| self.packages.get(idx))
    }

    pub fn enabled_package_count(&self) -> usize {
        self.packages
            .iter()
            .filter(|p| self.source_filters.get(&p.source).copied().unwrap_or(true))
            .count()
    }

    pub fn enabled_total_bytes(&self) -> u64 {
        self.packages
            .iter()
            .filter(|p| self.source_filters.get(&p.source).copied().unwrap_or(true))
            .fold(0u64, |acc, p| acc.saturating_add(p.size_bytes))
    }

    pub fn marked_packages(&self) -> Vec<&Package> {
        self.packages
            .iter()
            .filter(|p| {
                self.marked.contains(&p.id())
                    && self.source_filters.get(&p.source).copied().unwrap_or(true)
            })
            .collect()
    }

    pub fn marked_bytes(&self) -> u64 {
        self.marked_packages()
            .iter()
            .fold(0u64, |acc, p| acc.saturating_add(p.size_bytes))
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.visible_indices.is_empty() {
            return;
        }
        let len = self.visible_indices.len() as isize;
        let next = (self.selected as isize + delta).clamp(0, len - 1) as usize;
        self.selected = next;
        self.table_state.select(Some(next));
    }

    pub fn select_top(&mut self) {
        if !self.visible_indices.is_empty() {
            self.selected = 0;
            self.table_state.select(Some(0));
        }
    }

    pub fn select_bottom(&mut self) {
        if !self.visible_indices.is_empty() {
            let last = self.visible_indices.len() - 1;
            self.selected = last;
            self.table_state.select(Some(last));
        }
    }

    pub fn set_tab(&mut self, tab: Tab) {
        if self.active_tab != tab {
            self.active_tab = tab;
            self.selected = 0;
            self.recompute_visible();
        }
    }

    pub fn next_tab(&mut self) {
        self.set_tab(Tab::from_index(self.active_tab.index() + 1));
    }

    pub fn prev_tab(&mut self) {
        self.set_tab(Tab::from_index(
            self.active_tab.index() + Tab::ALL.len() - 1,
        ));
    }

    pub fn cycle_sort(&mut self) {
        self.sort_mode = self.sort_mode.next();
        self.recompute_visible();
        self.set_toast(format!("Sort: {}", self.sort_mode.label()), false);
    }

    pub fn cycle_sort_rev(&mut self) {
        self.sort_mode = self.sort_mode.prev();
        self.recompute_visible();
        self.set_toast(format!("Sort: {}", self.sort_mode.label()), false);
    }

    fn push_undo(&mut self) {
        self.undo_stack.push(self.marked.clone());
        if self.undo_stack.len() > 50 {
            self.undo_stack.remove(0);
        }
    }

    pub fn toggle_mark_selected(&mut self) {
        let Some(&pkg_idx) = self.visible_indices.get(self.selected) else {
            return;
        };
        let pkg_id = self.packages[pkg_idx].id();
        let pkg_name = self.packages[pkg_idx].name.clone();
        let is_pinned = self.packages[pkg_idx].pinned;
        if is_pinned && !self.marked.contains(&pkg_id) {
            self.set_toast(format!("'{pkg_name}' is pinned (unpin with p first)"), true);
            return;
        }
        self.push_undo();
        if !self.marked.remove(&pkg_id) {
            self.marked.insert(pkg_id);
        }
        if self.active_tab == Tab::Marked {
            self.recompute_visible();
        }
    }

    pub fn mark_all_visible(&mut self) {
        let targets: Vec<String> = self
            .visible_indices
            .iter()
            .map(|&i| &self.packages[i])
            .filter(|p| !p.pinned)
            .map(|p| p.id())
            .filter(|id| !self.marked.contains(id))
            .collect();
        if targets.is_empty() {
            self.set_toast("No unmarked unpinned visible packages", false);
            return;
        }
        self.push_undo();
        for id in targets {
            self.marked.insert(id);
        }
        self.set_toast(
            format!(
                "Marked {} packages ({})",
                self.marked_packages().len(),
                format_size(self.marked_bytes())
            ),
            false,
        );
    }

    pub fn clear_marks(&mut self) {
        if self.marked.is_empty() {
            return;
        }
        self.push_undo();
        self.marked.clear();
        if self.active_tab == Tab::Marked {
            self.recompute_visible();
        }
        self.set_toast("Cleared all marks", false);
    }

    pub fn undo_mark(&mut self) {
        let Some(prev) = self.undo_stack.pop() else {
            self.set_toast("Nothing to undo", false);
            return;
        };
        self.marked = prev;
        if self.active_tab == Tab::Marked {
            self.recompute_visible();
        }
        self.set_toast(
            format!("Undo: {} marked", self.marked_packages().len()),
            false,
        );
    }

    pub fn toggle_pin_selected(&mut self) {
        let Some(&pkg_idx) = self.visible_indices.get(self.selected) else {
            return;
        };
        let id = self.packages[pkg_idx].id();
        let name = self.packages[pkg_idx].name.clone();
        let pinned = self.state.toggle_pin(&id);
        match self.state.save() {
            Ok(()) => {
                for pkg in &mut self.packages {
                    if pkg.id() == id {
                        pkg.pinned = pinned;
                    }
                }
                if pinned {
                    self.marked.remove(&id);
                }
                let verb = if pinned { "Pinned" } else { "Unpinned" };
                self.set_toast(format!("{verb} {name}"), false);
            }
            Err(err) => {
                self.state.toggle_pin(&id);
                self.set_toast(format!("Failed to save state.toml: {err}"), true);
            }
        }
        if self.active_tab == Tab::Pinned || self.active_tab == Tab::Marked {
            self.recompute_visible();
        }
    }

    pub fn open_theme_picker(&mut self) {
        let selected = Theme::index_of(self.theme.name);
        self.modal = Modal::ThemePicker {
            original_theme: self.theme.name.to_string(),
            selected,
        };
    }

    pub fn preview_theme(&mut self, delta: isize) {
        if let Modal::ThemePicker { selected, .. } = &mut self.modal {
            let len = THEME_NAMES.len() as isize;
            let next = (*selected as isize + delta).rem_euclid(len) as usize;
            *selected = next;
            self.theme = Theme::by_name(THEME_NAMES[next]);
        }
    }

    pub fn confirm_theme(&mut self) {
        if let Modal::ThemePicker { selected, .. } = self.modal {
            let name = THEME_NAMES[selected];
            self.theme = Theme::by_name(name);
            self.config.theme = name.to_string();
            self.modal = Modal::None;
            match self.config.save() {
                Ok(()) => self.set_toast(format!("Theme: {name} (saved)"), false),
                Err(err) => {
                    self.set_toast(format!("Theme: {name} (save failed: {err})"), true);
                }
            }
        }
    }

    pub fn cancel_theme(&mut self) {
        if let Modal::ThemePicker { original_theme, .. } = &self.modal {
            self.theme = Theme::by_name(original_theme);
        }
        self.modal = Modal::None;
    }

    pub fn open_source_filter(&mut self) {
        self.modal = Modal::SourceFilter { selected: 0 };
    }

    pub fn move_source_filter(&mut self, delta: isize) {
        if let Modal::SourceFilter { selected } = &mut self.modal {
            let len = Source::ALL.len() as isize;
            *selected = (*selected as isize + delta).rem_euclid(len) as usize;
        }
    }

    pub fn toggle_source_filter(&mut self) {
        if let Modal::SourceFilter { selected } = self.modal {
            let src = Source::ALL[selected];
            let entry = self.source_filters.entry(src).or_insert(true);
            *entry = !*entry;
            self.recompute_visible();
        }
    }

    pub fn open_export(&mut self) {
        self.modal = Modal::Export { format_idx: 0 };
    }

    pub fn cycle_export_format(&mut self, delta: isize) {
        if let Modal::Export { format_idx } = &mut self.modal {
            let len = ExportFormat::ALL.len() as isize;
            *format_idx = (*format_idx as isize + delta).rem_euclid(len) as usize;
        }
    }

    pub fn perform_export(&mut self) {
        let format_idx = match self.modal {
            Modal::Export { format_idx } => format_idx,
            _ => return,
        };
        let fmt = ExportFormat::ALL[format_idx];
        let marked = self.marked_packages();
        let pkgs: Vec<&Package> = if marked.is_empty() {
            self.visible_indices
                .iter()
                .map(|&i| &self.packages[i])
                .collect()
        } else {
            marked
        };
        let exported_count = pkgs.len();
        let out_name = format!("trashit-manifest.{}", fmt.ext());
        let path = Path::new(&out_name);
        let result = export_manifest(&pkgs, fmt, path);
        self.modal = Modal::None;
        match result {
            Ok(()) => {
                self.set_toast(
                    format!("Exported {exported_count} pkgs to {out_name}"),
                    false,
                );
            }
            Err(err) => {
                self.set_toast(format!("Export failed: {err}"), true);
            }
        }
    }

    pub fn open_remove_confirm(&mut self) {
        let marked = self.marked_packages();
        let targets: Vec<&Package> = if !marked.is_empty() {
            marked.into_iter().filter(|p| !p.pinned).collect()
        } else if let Some(pkg) = self.selected_package() {
            if pkg.pinned {
                self.set_toast(
                    format!("'{}' is pinned (unpin with p first)", pkg.name),
                    true,
                );
                return;
            }
            vec![pkg]
        } else {
            self.set_toast("No package selected", true);
            return;
        };

        if targets.is_empty() {
            self.set_toast("No unpinned packages to remove", true);
            return;
        }

        let commands = build_remove_commands(&targets);
        let argvs = build_remove_argvs(&targets);
        if commands.is_empty() || argvs.is_empty() {
            self.set_toast("No safe remove commands generated", true);
            return;
        }

        let mut warnings = Vec::new();
        let mut total_bytes = 0u64;
        for pkg in &targets {
            total_bytes = total_bytes.saturating_add(pkg.size_bytes);
            if pkg.has_dependents() {
                warnings.push(format!(
                    "{}: required by {}",
                    pkg.name,
                    pkg.required_by.join(", ")
                ));
            }
        }
        self.modal = Modal::RemoveConfirm {
            commands,
            argvs,
            warnings,
            pkg_count: targets.len(),
            total_bytes,
        };
    }

    pub fn confirm_remove_emit(&mut self) {
        if let Modal::RemoveConfirm { commands, .. } = &self.modal {
            if commands.is_empty() {
                self.modal = Modal::None;
                return;
            }
            let joined = commands.join(" && ");
            self.outcome = TuiOutcome::EmitCommand(joined);
            self.should_quit = true;
            self.modal = Modal::None;
        }
    }

    pub fn confirm_remove_execute(&mut self) {
        if let Modal::RemoveConfirm { argvs, .. } = &self.modal {
            if argvs.is_empty() {
                self.modal = Modal::None;
                return;
            }
            self.outcome = TuiOutcome::ExecuteCommand(argvs.clone());
            self.should_quit = true;
            self.modal = Modal::None;
        }
    }
}

pub fn export_manifest(
    packages: &[&Package],
    format: ExportFormat,
    path: &Path,
) -> Result<(), TrashitError> {
    let cli_fmt = match format {
        ExportFormat::Toml => crate::cli::ExportFormat::Toml,
        ExportFormat::Json => crate::cli::ExportFormat::Json,
        ExportFormat::Txt => crate::cli::ExportFormat::Txt,
    };
    let content = crate::cli::serialize_manifest(packages, cli_fmt)?;

    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(TrashitError::State(format!(
                "refusing to overwrite symlink {}",
                path.display()
            )));
        }
    }

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("trashit-manifest");
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = parent.join(format!(".{file_name}.tmp.{}.{nanos}", std::process::id()));

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&tmp_path)?;
    if let Err(err) = file
        .write_all(content.as_bytes())
        .and_then(|()| file.sync_all())
    {
        drop(file);
        let _ = fs::remove_file(&tmp_path);
        return Err(TrashitError::Io(err));
    }
    drop(file);

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(TrashitError::Io(err));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::UsageStats;

    fn pkg(name: &str, source: Source, bucket: Bucket, size: u64, hits: u64) -> Package {
        Package {
            name: name.to_string(),
            display_name: name.to_string(),
            version: "1.0".to_string(),
            description: format!("desc for {name}"),
            size_bytes: size,
            install_date: "2025-01-01".to_string(),
            install_epoch: Some(1_735_689_600 + hits * 100),
            required_by: Vec::new(),
            optional_for: Vec::new(),
            binary_names: vec![format!("{name}-bin")],
            source,
            bucket,
            usage: UsageStats {
                hits,
                last_seen: Some(1_735_689_600),
            },
            pinned: false,
            remove_cmd_arg: name.to_string(),
        }
    }

    fn sample_app() -> App {
        let packages = vec![
            pkg("firefox", Source::Native, Bucket::Gui, 300, 50),
            pkg("ripgrep", Source::Cargo, Bucket::Cli, 100, 2),
            pkg("ollama", Source::Aur, Bucket::Infra, 900, 0),
        ];
        App::new(packages, Config::default(), State::default())
    }

    #[test]
    fn filters_by_tab_source_and_search() {
        let mut app = sample_app();
        assert_eq!(app.visible_indices.len(), 3);

        app.set_tab(Tab::Cli);
        assert_eq!(app.visible_indices.len(), 1);
        assert_eq!(app.selected_package().unwrap().name, "ripgrep");

        app.set_tab(Tab::All);
        app.source_filters.insert(Source::Aur, false);
        app.recompute_visible();
        assert_eq!(app.visible_indices.len(), 2);

        app.search_query = "firefox-bin".to_string();
        app.recompute_visible();
        assert_eq!(app.visible_indices.len(), 1);
        assert_eq!(app.selected_package().unwrap().name, "firefox");
    }

    #[test]
    fn sorts_by_size_name_and_usage() {
        let mut app = sample_app();
        assert_eq!(app.selected_package().unwrap().name, "ollama");

        app.sort_mode = SortMode::SizeAsc;
        app.recompute_visible();
        assert_eq!(app.selected_package().unwrap().name, "ripgrep");

        app.sort_mode = SortMode::NameAsc;
        app.recompute_visible();
        assert_eq!(app.selected_package().unwrap().name, "firefox");

        app.sort_mode = SortMode::UsageAsc;
        app.recompute_visible();
        assert_eq!(app.selected_package().unwrap().name, "ollama");
    }

    #[test]
    fn marks_clears_and_undoes() {
        let mut app = sample_app();
        app.toggle_mark_selected();
        assert_eq!(app.marked.len(), 1);
        assert_eq!(app.marked_bytes(), 900);

        app.mark_all_visible();
        assert_eq!(app.marked.len(), 3);

        app.clear_marks();
        assert_eq!(app.marked.len(), 0);

        app.undo_mark();
        assert_eq!(app.marked.len(), 3);

        app.undo_mark();
        assert_eq!(app.marked.len(), 1);
    }

    #[test]
    fn theme_picker_previews_and_cancels() {
        let mut app = sample_app();
        assert_eq!(app.theme.name, "obsidian");
        app.open_theme_picker();
        app.preview_theme(1);
        assert_eq!(app.theme.name, "amber");
        app.cancel_theme();
        assert_eq!(app.theme.name, "obsidian");
    }
}
