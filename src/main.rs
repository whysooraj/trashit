mod scanner;

use std::collections::HashSet;
use std::io::{self, Write};
use std::process::{Command, Stdio};

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, TableState, Tabs, Wrap};
use ratatui::{Frame, Terminal};

use scanner::{format_size, scan_all, Bucket, Package, Source};

#[derive(Clone, Copy, PartialEq, Eq)]
enum FilterTab {
    All,
    Gui,
    Cli,
    Infra,
}

impl FilterTab {
    const ALL: [FilterTab; 4] = [
        FilterTab::All,
        FilterTab::Gui,
        FilterTab::Cli,
        FilterTab::Infra,
    ];

    fn next(self) -> Self {
        match self {
            FilterTab::All => FilterTab::Gui,
            FilterTab::Gui => FilterTab::Cli,
            FilterTab::Cli => FilterTab::Infra,
            FilterTab::Infra => FilterTab::All,
        }
    }

    fn matches(self, pkg: &Package) -> bool {
        match self {
            FilterTab::All => true,
            FilterTab::Gui => pkg.bucket == Bucket::Gui,
            FilterTab::Cli => pkg.bucket == Bucket::Cli,
            FilterTab::Infra => pkg.bucket == Bucket::Infra,
        }
    }

    fn index(self) -> usize {
        match self {
            FilterTab::All => 0,
            FilterTab::Gui => 1,
            FilterTab::Cli => 2,
            FilterTab::Infra => 3,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortMode {
    SizeDesc,
    NameAsc,
    DateOldest,
    DateNewest,
    Source,
}

impl SortMode {
    fn next(self) -> Self {
        match self {
            SortMode::SizeDesc => SortMode::NameAsc,
            SortMode::NameAsc => SortMode::DateOldest,
            SortMode::DateOldest => SortMode::DateNewest,
            SortMode::DateNewest => SortMode::Source,
            SortMode::Source => SortMode::SizeDesc,
        }
    }

    fn label(self) -> &'static str {
        match self {
            SortMode::SizeDesc => "size desc",
            SortMode::NameAsc => "name",
            SortMode::DateOldest => "oldest",
            SortMode::DateNewest => "newest",
            SortMode::Source => "source",
        }
    }
}

struct App {
    packages: Vec<Package>,
    filtered: Vec<usize>,
    marked: HashSet<String>,
    tab: FilterTab,
    sort: SortMode,
    search: String,
    searching: bool,
    confirm_modal: bool,
    status: String,
    table_state: TableState,
    emit_cmd: Option<String>,
}

impl App {
    fn new(packages: Vec<Package>) -> Self {
        let mut app = Self {
            packages,
            filtered: Vec::new(),
            marked: HashSet::new(),
            tab: FilterTab::All,
            sort: SortMode::SizeDesc,
            search: String::new(),
            searching: false,
            confirm_modal: false,
            status: String::new(),
            table_state: TableState::default(),
            emit_cmd: None,
        };
        app.recompute();
        app
    }

    fn recompute(&mut self) {
        let q = self.search.to_ascii_lowercase();
        let prev_name = self.selected_package().map(|p| p.name.clone());

        self.filtered = self
            .packages
            .iter()
            .enumerate()
            .filter(|(_, p)| self.tab.matches(p))
            .filter(|(_, p)| {
                if q.is_empty() {
                    return true;
                }
                p.name.to_ascii_lowercase().contains(&q)
                    || p.description.to_ascii_lowercase().contains(&q)
            })
            .map(|(idx, _)| idx)
            .collect();

        let pkgs = &self.packages;
        match self.sort {
            SortMode::SizeDesc => self
                .filtered
                .sort_by(|&a, &b| pkgs[b].size_bytes.cmp(&pkgs[a].size_bytes).then_with(|| pkgs[a].name.cmp(&pkgs[b].name))),
            SortMode::NameAsc => self
                .filtered
                .sort_by(|&a, &b| pkgs[a].name.cmp(&pkgs[b].name)),
            SortMode::DateOldest => self.filtered.sort_by(|&a, &b| {
                let ka = if pkgs[a].install_sort_key.is_empty() { "99999999999999" } else { &pkgs[a].install_sort_key };
                let kb = if pkgs[b].install_sort_key.is_empty() { "99999999999999" } else { &pkgs[b].install_sort_key };
                ka.cmp(kb).then_with(|| pkgs[b].size_bytes.cmp(&pkgs[a].size_bytes))
            }),
            SortMode::DateNewest => self.filtered.sort_by(|&a, &b| {
                pkgs[b].install_sort_key.cmp(&pkgs[a].install_sort_key).then_with(|| pkgs[b].size_bytes.cmp(&pkgs[a].size_bytes))
            }),
            SortMode::Source => self.filtered.sort_by(|&a, &b| {
                pkgs[a].source.label().cmp(pkgs[b].source.label()).then_with(|| pkgs[b].size_bytes.cmp(&pkgs[a].size_bytes))
            }),
        }

        if self.filtered.is_empty() {
            self.table_state.select(None);
        } else if let Some(name) = prev_name {
            let pos = self.filtered.iter().position(|&i| self.packages[i].name == name).unwrap_or(0);
            self.table_state.select(Some(pos));
        } else {
            self.table_state.select(Some(0));
        }
    }

    fn selected_package(&self) -> Option<&Package> {
        let pos = self.table_state.selected()?;
        let idx = *self.filtered.get(pos)?;
        self.packages.get(idx)
    }

    fn move_selection(&mut self, delta: isize) {
        if self.filtered.is_empty() {
            self.table_state.select(None);
            return;
        }
        let len = self.filtered.len() as isize;
        let cur = self.table_state.selected().unwrap_or(0) as isize;
        let next = (cur + delta).clamp(0, len - 1) as usize;
        self.table_state.select(Some(next));
    }

    fn toggle_mark(&mut self) {
        let Some(name) = self.selected_package().map(|p| p.name.clone()) else {
            return;
        };
        if !self.marked.remove(&name) {
            self.marked.insert(name);
        }
    }

    fn marked_stats(&self) -> (usize, u64) {
        let mut count = 0usize;
        let mut bytes = 0u64;
        for p in &self.packages {
            if self.marked.contains(&p.name) {
                count += 1;
                bytes += p.size_bytes;
            }
        }
        (count, bytes)
    }

    fn build_remove_command(&self) -> Option<String> {
        let mut pacman_pkgs: Vec<&str> = Vec::new();
        let mut flatpak_pkgs: Vec<&str> = Vec::new();
        for p in &self.packages {
            if !self.marked.contains(&p.name) {
                continue;
            }
            match p.source {
                Source::Native | Source::Aur => pacman_pkgs.push(&p.name),
                Source::Flatpak => flatpak_pkgs.push(&p.name),
            }
        }
        pacman_pkgs.sort_unstable();
        flatpak_pkgs.sort_unstable();

        let mut cmds = Vec::new();
        if !pacman_pkgs.is_empty() {
            cmds.push(format!("sudo pacman -Rns {}", pacman_pkgs.join(" ")));
        }
        if !flatpak_pkgs.is_empty() {
            cmds.push(format!("flatpak uninstall {}", flatpak_pkgs.join(" ")));
        }
        if cmds.is_empty() {
            None
        } else {
            Some(cmds.join(" && "))
        }
    }

    fn tab_counts(&self) -> [usize; 4] {
        let mut c = [0usize; 4];
        c[0] = self.packages.len();
        for p in &self.packages {
            match p.bucket {
                Bucket::Gui => c[1] += 1,
                Bucket::Cli => c[2] += 1,
                Bucket::Infra => c[3] += 1,
            }
        }
        c
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let packages = scan_all()?;
    let mut app = App::new(packages);

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let run_res = run_loop(&mut terminal, &mut app);

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    if let Err(err) = run_res {
        eprintln!("trashit error: {err}");
        std::process::exit(1);
    }

    if let Some(cmd) = app.emit_cmd {
        let copied = try_copy_clipboard(&cmd);
        println!("{cmd}");
        if copied {
            eprintln!("(copied to clipboard)");
        }
    }
    Ok(())
}

fn try_copy_clipboard(text: &str) -> bool {
    for (bin, args) in [
        ("wl-copy", &[][..]),
        ("xclip", &["-selection", "clipboard"][..]),
    ] {
        if let Ok(mut child) = Command::new(bin)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                if stdin.write_all(text.as_bytes()).is_ok() {
                    drop(stdin);
                    if child.wait().map(|s| s.success()).unwrap_or(false) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> io::Result<()> {
    loop {
        terminal.draw(|f| draw(f, app))?;

        if let Event::Key(key) = event::read()? {
            if key.kind != KeyEventKind::Press {
                continue;
            }
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                return Ok(());
            }

            if app.confirm_modal {
                match key.code {
                    KeyCode::Enter | KeyCode::Char('y') => {
                        app.emit_cmd = app.build_remove_command();
                        return Ok(());
                    }
                    KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('q') => {
                        app.confirm_modal = false;
                    }
                    _ => {}
                }
                continue;
            }

            if app.searching {
                match key.code {
                    KeyCode::Esc => {
                        app.searching = false;
                        app.search.clear();
                        app.recompute();
                    }
                    KeyCode::Enter => {
                        app.searching = false;
                    }
                    KeyCode::Backspace => {
                        app.search.pop();
                        app.recompute();
                    }
                    KeyCode::Char(c) => {
                        app.search.push(c);
                        app.recompute();
                    }
                    _ => {}
                }
                continue;
            }

            match key.code {
                KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                KeyCode::Down | KeyCode::Char('j') => app.move_selection(1),
                KeyCode::Up | KeyCode::Char('k') => app.move_selection(-1),
                KeyCode::PageDown => app.move_selection(15),
                KeyCode::PageUp => app.move_selection(-15),
                KeyCode::Home | KeyCode::Char('g') => {
                    if !app.filtered.is_empty() {
                        app.table_state.select(Some(0));
                    }
                }
                KeyCode::End | KeyCode::Char('G') => {
                    if !app.filtered.is_empty() {
                        app.table_state.select(Some(app.filtered.len() - 1));
                    }
                }
                KeyCode::Tab => {
                    app.tab = app.tab.next();
                    app.recompute();
                }
                KeyCode::Char('1') => {
                    app.tab = FilterTab::All;
                    app.recompute();
                }
                KeyCode::Char('2') => {
                    app.tab = FilterTab::Gui;
                    app.recompute();
                }
                KeyCode::Char('3') => {
                    app.tab = FilterTab::Cli;
                    app.recompute();
                }
                KeyCode::Char('4') => {
                    app.tab = FilterTab::Infra;
                    app.recompute();
                }
                KeyCode::Char('s') => {
                    app.sort = app.sort.next();
                    app.recompute();
                }
                KeyCode::Char('/') => {
                    app.searching = true;
                }
                KeyCode::Char(' ') => {
                    app.toggle_mark();
                }
                KeyCode::Char('c') => {
                    app.marked.clear();
                    app.status = "cleared marks".to_string();
                }
                KeyCode::Char('d') | KeyCode::Enter => {
                    if app.build_remove_command().is_some() {
                        app.confirm_modal = true;
                    } else {
                        app.status = "mark packages with Space first".to_string();
                    }
                }
                KeyCode::Char('r') => {
                    match scan_all() {
                        Ok(pkgs) => {
                            app.packages = pkgs;
                            app.recompute();
                            app.status = "refreshed".to_string();
                        }
                        Err(e) => {
                            app.status = e;
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn draw(f: &mut Frame, app: &mut App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(8),
            Constraint::Length(4),
            Constraint::Length(1),
        ])
        .split(f.area());

    let counts = app.tab_counts();
    let tab_titles = FilterTab::ALL
        .iter()
        .zip(counts.iter())
        .map(|(t, c)| {
            let name = match t {
                FilterTab::All => "All",
                FilterTab::Gui => "GUI",
                FilterTab::Cli => "CLI",
                FilterTab::Infra => "Infra",
            };
            format!("{name} ({c})")
        })
        .collect::<Vec<_>>();

    let (marked_count, marked_bytes) = app.marked_stats();
    let header_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(40), Constraint::Length(34)])
        .split(chunks[0]);

    let tabs = Tabs::new(tab_titles)
        .select(app.tab.index())
        .block(Block::default().borders(Borders::ALL).title(" trashit "))
        .highlight_style(Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))
        .divider(" | ");
    f.render_widget(tabs, header_chunks[0]);

    let summary_text = if marked_count > 0 {
        format!("marked: {} ({})", marked_count, format_size(marked_bytes))
    } else {
        format!("sort: {} | shown: {}", app.sort.label(), app.filtered.len())
    };
    let summary_style = if marked_count > 0 {
        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Gray)
    };
    let summary = Paragraph::new(summary_text)
        .style(summary_style)
        .block(Block::default().borders(Borders::ALL));
    f.render_widget(summary, header_chunks[1]);

    let rows: Vec<Row> = app
        .filtered
        .iter()
        .map(|&idx| {
            let p = &app.packages[idx];
            let marked = app.marked.contains(&p.name);
            let mark_cell = if marked { "[x]" } else { "[ ]" };
            let warn = if p.has_dependents() { " !" } else { "" };
            let style = if marked {
                Style::default().fg(Color::Yellow)
            } else {
                Style::default()
            };
            Row::new(vec![
                Cell::from(mark_cell),
                Cell::from(format!("{}{warn}", p.name)),
                Cell::from(format_size(p.size_bytes)),
                Cell::from(p.bucket.label()),
                Cell::from(p.source.label()),
                Cell::from(p.description.clone()),
            ])
            .style(style)
        })
        .collect();

    let table = Table::new(
        rows,
        [
            Constraint::Length(4),
            Constraint::Length(28),
            Constraint::Length(11),
            Constraint::Length(6),
            Constraint::Length(8),
            Constraint::Min(20),
        ],
    )
    .header(
        Row::new(vec!["", "Package", "Size", "Type", "Source", "Description"])
            .style(Style::default().fg(Color::DarkGray).add_modifier(Modifier::BOLD)),
    )
    .block(Block::default().borders(Borders::ALL))
    .row_highlight_style(
        Style::default()
            .bg(Color::DarkGray)
            .add_modifier(Modifier::BOLD),
    )
    .highlight_symbol("> ");
    f.render_stateful_widget(table, chunks[1], &mut app.table_state);

    let detail_text = match app.selected_package() {
        Some(p) => {
            let req = if p.required_by.is_empty() {
                "none".to_string()
            } else {
                p.required_by.join(", ")
            };
            let opt = if p.optional_for.is_empty() {
                "none".to_string()
            } else {
                p.optional_for.join(", ")
            };
            let date = if p.install_date.is_empty() {
                "unknown"
            } else {
                &p.install_date
            };
            format!(
                "{} {}  [{} | {} | {}]\n{}\ninstalled: {}   required by: {}   optional for: {}",
                p.display_name,
                p.version,
                p.source.label(),
                p.bucket.label(),
                format_size(p.size_bytes),
                p.description,
                date,
                req,
                opt
            )
        }
        None => "no matching packages".to_string(),
    };
    let detail = Paragraph::new(detail_text)
        .block(Block::default().borders(Borders::ALL).title(" detail "))
        .wrap(Wrap { trim: true });
    f.render_widget(detail, chunks[2]);

    let footer_text = if app.searching {
        format!("/{}_   (Enter keep, Esc clear)", app.search)
    } else if !app.status.is_empty() {
        format!("{} | Space mark  d remove-cmd  / search  Tab bucket  s sort  q quit", app.status)
    } else {
        "Space mark  c clear  d remove-cmd  / search  Tab/1-4 bucket  s sort  r refresh  q quit".to_string()
    };
    let footer = Paragraph::new(footer_text).style(Style::default().fg(Color::DarkGray));
    f.render_widget(footer, chunks[3]);

    if app.confirm_modal {
        let cmd = app.build_remove_command().unwrap_or_default();
        let area = centered_rect(80, 35, f.area());
        f.render_widget(Clear, area);
        let modal_text = format!(
            "Marked {} package(s) — reclaim {}.\n\nExit & print/copy command:\n{}\n\n[Enter / y] exit & emit command    [Esc / n] cancel",
            marked_count,
            format_size(marked_bytes),
            cmd
        );
        let modal = Paragraph::new(modal_text)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" confirm remove command ")
                    .border_style(Style::default().fg(Color::Yellow)),
            )
            .wrap(Wrap { trim: false });
        f.render_widget(modal, area);
    }
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vertical[1])[1]
}
