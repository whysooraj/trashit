use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, Wrap};
use ratatui::Frame;

use crate::model::{build_remove_commands, format_age, format_size, sanitize_terminal, Source};
use crate::tui::app::{App, ExportFormat, Modal, Tab};
use crate::tui::theme::THEME_NAMES;
use crate::tui::widgets::{footprint_gauge_spans, heat_span, size_bar_span, source_badge};

pub fn render(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    let theme = app.theme;

    frame.render_widget(Block::default().style(Style::default().bg(theme.bg)), area);

    let show_gauge = !app.marked_packages().is_empty();
    let header_height = if show_gauge { 4 } else { 3 };
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(header_height),
            Constraint::Min(8),
            Constraint::Length(2),
        ])
        .split(area);

    render_header(frame, app, chunks[0], show_gauge);
    render_body(frame, app, chunks[1]);
    render_footer(frame, app, chunks[2]);

    match &app.modal {
        Modal::None => {}
        Modal::Help => render_help_modal(frame, app, area),
        Modal::ThemePicker { selected, .. } => render_theme_modal(frame, app, area, *selected),
        Modal::SourceFilter { selected } => render_source_modal(frame, app, area, *selected),
        Modal::Export { format_idx } => render_export_modal(frame, app, area, *format_idx),
        Modal::RemoveConfirm {
            commands,
            warnings,
            pkg_count,
            total_bytes,
            ..
        } => render_remove_modal(
            frame,
            app,
            area,
            commands,
            warnings,
            *pkg_count,
            *total_bytes,
        ),
    }
}

fn render_header(frame: &mut Frame, app: &App, area: Rect, show_gauge: bool) {
    let theme = app.theme;
    let block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.surface));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let rows = if show_gauge {
        Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Length(1),
            ])
            .split(inner)
    } else {
        Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(1), Constraint::Length(1)])
            .split(inner)
    };

    // Row 0: Brand + totals + sort indicator
    let top_line = Line::from(vec![
        Span::styled(
            " TRASHIT ",
            Style::default()
                .bg(theme.accent)
                .fg(theme.badge_fg)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ", Style::default()),
        Span::styled(
            format!("{} pkgs", app.enabled_package_count()),
            Style::default().fg(theme.text),
        ),
        Span::styled("  |  ", Style::default().fg(theme.border)),
        Span::styled(
            format_size(app.enabled_total_bytes()),
            Style::default()
                .fg(theme.accent_alt)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  |  ", Style::default().fg(theme.border)),
        Span::styled(
            format!("sort: {}", app.sort_mode.label()),
            Style::default().fg(theme.muted),
        ),
        Span::styled("  |  ", Style::default().fg(theme.border)),
        Span::styled(
            format!("theme: {}", app.theme.name),
            Style::default().fg(theme.muted),
        ),
    ]);
    frame.render_widget(Paragraph::new(top_line), rows[0]);

    // Row 1: Tab bar + search box
    let mut tab_spans = Vec::new();
    for tab in Tab::ALL {
        let label = format!(" {} ", tab.label());
        let style = if tab == app.active_tab {
            Style::default()
                .bg(theme.row_select_bg)
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.muted)
        };
        tab_spans.push(Span::styled(label, style));
        if tab == Tab::Marked {
            let marked_count = app.marked_packages().len();
            if marked_count > 0 {
                tab_spans.push(Span::styled(
                    format!("({marked_count})"),
                    Style::default().fg(theme.accent_alt),
                ));
            }
        }
        tab_spans.push(Span::raw(" "));
    }
    if app.search_mode || !app.search_query.is_empty() {
        tab_spans.push(Span::styled("  / ", Style::default().fg(theme.accent)));
        let cursor = if app.search_mode { "_" } else { "" };
        tab_spans.push(Span::styled(
            format!("{}{}", sanitize_terminal(&app.search_query), cursor),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(tab_spans)), rows[1]);

    // Row 2: Live reclaim gauge when items are marked
    if show_gauge {
        let gauge_width = inner.width.saturating_sub(34).clamp(10, 40) as usize;
        let spans = footprint_gauge_spans(
            "Reclaim",
            app.marked_bytes(),
            app.enabled_total_bytes(),
            gauge_width,
            &theme,
        );
        frame.render_widget(Paragraph::new(Line::from(spans)), rows[2]);
    }
}

fn render_body(frame: &mut Frame, app: &mut App, area: Rect) {
    if area.width >= 110 {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(50), Constraint::Length(36)])
            .split(area);
        render_table(frame, app, cols[0]);
        render_inspector(frame, app, cols[1]);
    } else {
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(6), Constraint::Length(5)])
            .split(area);
        render_table(frame, app, rows[0]);
        render_compact_detail(frame, app, rows[1]);
    }
}

fn render_table(frame: &mut Frame, app: &mut App, area: Rect) {
    let theme = app.theme;
    app.page_size = area.height.saturating_sub(4).max(1) as usize;
    let compact = area.width < 80;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border))
        .title(Span::styled(
            format!(" Packages ({}) ", app.visible_indices.len()),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(theme.bg));

    let header_cells = if compact {
        vec![
            Cell::from(" "),
            Cell::from("Package"),
            Cell::from("Src"),
            Cell::from("Size"),
            Cell::from("Usage"),
        ]
    } else {
        vec![
            Cell::from(" "),
            Cell::from("Package"),
            Cell::from("Src"),
            Cell::from("Size"),
            Cell::from("Share"),
            Cell::from("Usage"),
            Cell::from("Age"),
        ]
    };
    let header = Row::new(header_cells)
        .style(
            Style::default()
                .fg(theme.muted)
                .add_modifier(Modifier::BOLD),
        )
        .height(1);

    let max_size = app.max_visible_bytes.max(1);
    let rows: Vec<Row> = app
        .visible_indices
        .iter()
        .map(|&idx| {
            let pkg = &app.packages[idx];
            let id = pkg.id();
            let flag = if app.marked.contains(&id) {
                Span::styled(
                    "x",
                    Style::default()
                        .fg(theme.danger)
                        .add_modifier(Modifier::BOLD),
                )
            } else if pkg.pinned {
                Span::styled(
                    "P",
                    Style::default()
                        .fg(theme.accent_alt)
                        .add_modifier(Modifier::BOLD),
                )
            } else {
                Span::raw(" ")
            };
            let ratio = pkg.size_bytes as f64 / max_size as f64;
            let age = format_age(pkg.install_epoch, app.now_epoch);
            let name_style = if pkg.has_dependents() {
                Style::default().fg(theme.warn)
            } else {
                Style::default().fg(theme.text)
            };
            if compact {
                Row::new(vec![
                    Cell::from(Line::from(flag)),
                    Cell::from(Span::styled(
                        sanitize_terminal(&pkg.display_name),
                        name_style,
                    )),
                    Cell::from(Line::from(source_badge(pkg.source, &theme))),
                    Cell::from(Span::styled(
                        format!("{:>10}", format_size(pkg.size_bytes)),
                        Style::default().fg(theme.text),
                    )),
                    Cell::from(Line::from(heat_span(pkg.usage, app.now_epoch, &theme))),
                ])
            } else {
                Row::new(vec![
                    Cell::from(Line::from(flag)),
                    Cell::from(Span::styled(
                        sanitize_terminal(&pkg.display_name),
                        name_style,
                    )),
                    Cell::from(Line::from(source_badge(pkg.source, &theme))),
                    Cell::from(Span::styled(
                        format!("{:>10}", format_size(pkg.size_bytes)),
                        Style::default().fg(theme.text),
                    )),
                    Cell::from(Line::from(size_bar_span(ratio, 10, &theme))),
                    Cell::from(Line::from(heat_span(pkg.usage, app.now_epoch, &theme))),
                    Cell::from(Span::styled(
                        format!("{:>7}", age),
                        Style::default().fg(theme.muted),
                    )),
                ])
            }
        })
        .collect();

    let widths: Vec<Constraint> = if compact {
        vec![
            Constraint::Length(2),
            Constraint::Min(14),
            Constraint::Length(6),
            Constraint::Length(11),
            Constraint::Length(14),
        ]
    } else {
        vec![
            Constraint::Length(2),
            Constraint::Min(18),
            Constraint::Length(6),
            Constraint::Length(11),
            Constraint::Length(11),
            Constraint::Length(14),
            Constraint::Length(7),
        ]
    };

    let table = Table::new(rows, widths)
        .header(header)
        .block(block)
        .row_highlight_style(
            Style::default()
                .bg(theme.row_select_bg)
                .fg(theme.row_select_fg)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");

    frame.render_stateful_widget(table, area, &mut app.table_state);
}

fn render_inspector(frame: &mut Frame, app: &App, area: Rect) {
    let theme = app.theme;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focus))
        .title(Span::styled(
            " Inspector ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(theme.surface));

    let Some(pkg) = app.selected_package() else {
        let p = Paragraph::new("No package matches current filter.")
            .style(Style::default().fg(theme.muted))
            .block(block);
        frame.render_widget(p, area);
        return;
    };

    let total_enabled = app.enabled_total_bytes();
    let share_pct = if total_enabled == 0 {
        0.0
    } else {
        pkg.size_bytes as f64 / total_enabled as f64 * 100.0
    };
    let cmds = build_remove_commands(&[pkg]);
    let cmd_str = cmds
        .first()
        .map(|s| sanitize_terminal(s))
        .unwrap_or_else(|| "-".to_string());
    let bins = if pkg.binary_names.is_empty() {
        "none".to_string()
    } else {
        sanitize_terminal(&pkg.binary_names.join(", "))
    };
    let req_by = if pkg.required_by.is_empty() {
        "none".to_string()
    } else {
        sanitize_terminal(&pkg.required_by.join(", "))
    };

    let mut lines = vec![
        Line::from(Span::styled(
            sanitize_terminal(&pkg.display_name),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        )),
        Line::from(vec![
            source_badge(pkg.source, &theme),
            Span::raw(" "),
            Span::styled(
                format!(
                    "{}  v{}",
                    pkg.bucket.label(),
                    sanitize_terminal(&pkg.version)
                ),
                Style::default().fg(theme.muted),
            ),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled("Size   ", Style::default().fg(theme.muted)),
            Span::styled(
                format!("{} ({share_pct:.2}%)", format_size(pkg.size_bytes)),
                Style::default().fg(theme.accent_alt),
            ),
        ]),
        Line::from(vec![
            Span::styled("Usage  ", Style::default().fg(theme.muted)),
            heat_span(pkg.usage, app.now_epoch, &theme),
        ]),
        Line::from(vec![
            Span::styled("Age    ", Style::default().fg(theme.muted)),
            Span::styled(
                format!(
                    "{} ({})",
                    format_age(pkg.install_epoch, app.now_epoch),
                    if pkg.install_date.is_empty() {
                        "unknown".to_string()
                    } else {
                        sanitize_terminal(&pkg.install_date)
                    }
                ),
                Style::default().fg(theme.text),
            ),
        ]),
        Line::from(vec![
            Span::styled("Pinned ", Style::default().fg(theme.muted)),
            Span::styled(
                if pkg.pinned { "yes" } else { "no" },
                Style::default().fg(if pkg.pinned {
                    theme.accent_alt
                } else {
                    theme.muted
                }),
            ),
        ]),
        Line::from(""),
        Line::from(Span::styled("Bins", Style::default().fg(theme.muted))),
        Line::from(Span::styled(bins, Style::default().fg(theme.text))),
        Line::from(""),
        Line::from(Span::styled(
            "Required By",
            Style::default().fg(theme.muted),
        )),
        Line::from(Span::styled(
            req_by,
            Style::default().fg(if pkg.has_dependents() {
                theme.warn
            } else {
                theme.ok
            }),
        )),
        Line::from(""),
        Line::from(Span::styled("Remove Cmd", Style::default().fg(theme.muted))),
        Line::from(Span::styled(cmd_str, Style::default().fg(theme.danger))),
    ];

    if !pkg.description.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Description",
            Style::default().fg(theme.muted),
        )));
        lines.push(Line::from(Span::styled(
            sanitize_terminal(&pkg.description),
            Style::default().fg(theme.text),
        )));
    }

    let p = Paragraph::new(lines).block(block).wrap(Wrap { trim: true });
    frame.render_widget(p, area);
}

fn render_compact_detail(frame: &mut Frame, app: &App, area: Rect) {
    let theme = app.theme;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focus))
        .style(Style::default().bg(theme.surface));

    let text = if let Some(pkg) = app.selected_package() {
        let cmd = build_remove_commands(&[pkg])
            .into_iter()
            .next()
            .map(|s| sanitize_terminal(&s))
            .unwrap_or_default();
        vec![
            Line::from(vec![
                source_badge(pkg.source, &theme),
                Span::raw(" "),
                Span::styled(
                    format!(
                        "{} v{}",
                        sanitize_terminal(&pkg.name),
                        sanitize_terminal(&pkg.version)
                    ),
                    Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  |  {}", format_size(pkg.size_bytes)),
                    Style::default().fg(theme.accent_alt),
                ),
            ]),
            Line::from(Span::styled(
                sanitize_terminal(&pkg.description),
                Style::default().fg(theme.muted),
            )),
            Line::from(Span::styled(cmd, Style::default().fg(theme.danger))),
        ]
    } else {
        vec![Line::from(Span::styled(
            "No package selected.",
            Style::default().fg(theme.muted),
        ))]
    };

    frame.render_widget(
        Paragraph::new(text).block(block).wrap(Wrap { trim: true }),
        area,
    );
}

fn render_footer(frame: &mut Frame, app: &App, area: Rect) {
    let theme = app.theme;
    let status = if let Some(toast) = &app.toast {
        let color = if toast.is_error {
            theme.danger
        } else {
            theme.ok
        };
        Line::from(Span::styled(
            format!(" {} ", sanitize_terminal(&toast.message)),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ))
    } else {
        Line::from(vec![
            key_hint("j/k", "move", &theme),
            key_hint("Space", "mark", &theme),
            key_hint("p", "pin", &theme),
            key_hint("u", "undo", &theme),
            key_hint("/", "search", &theme),
            key_hint("s", "sort", &theme),
            key_hint("f", "sources", &theme),
            key_hint("t", "theme", &theme),
            key_hint("e", "export", &theme),
            key_hint("d", "remove", &theme),
            key_hint("?", "help", &theme),
            key_hint("q", "quit", &theme),
        ])
    };
    let bar = Paragraph::new(status)
        .style(Style::default().bg(theme.surface))
        .wrap(Wrap { trim: true });
    frame.render_widget(bar, area);
}

fn key_hint(key: &str, label: &str, theme: &crate::tui::theme::Theme) -> Span<'static> {
    Span::styled(
        format!(" [{key}] {label} "),
        Style::default().fg(theme.muted),
    )
}

fn centered_rect(percent_x: u16, height: u16, area: Rect) -> Rect {
    let width = (area.width.saturating_mul(percent_x) / 100)
        .max(40)
        .min(area.width.saturating_sub(2));
    let h = height.min(area.height.saturating_sub(2));
    let x = area.x + (area.width.saturating_sub(width)) / 2;
    let y = area.y + (area.height.saturating_sub(h)) / 2;
    Rect::new(x, y, width, h)
}

fn render_help_modal(frame: &mut Frame, app: &App, area: Rect) {
    let theme = app.theme;
    let popup = centered_rect(60, 18, area);
    frame.render_widget(Clear, popup);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.accent))
        .title(" Keybindings (Esc/q to close) ")
        .style(Style::default().bg(theme.surface).fg(theme.text));

    let lines = vec![
        Line::from("j/k, Up/Down    Move selection"),
        Line::from("g/G, Home/End   Jump to top / bottom"),
        Line::from("PgUp/PgDn       Page up / down"),
        Line::from("Tab/Shift-Tab   Next / previous tab (or 1-6)"),
        Line::from("s / S           Cycle sort forward / backward"),
        Line::from("/               Live search (Esc clears/exits)"),
        Line::from("Space           Toggle mark on selected package"),
        Line::from("a / c / u       Mark all visible / clear / undo"),
        Line::from("p               Pin/unpin (saved to state.toml)"),
        Line::from("f               Toggle package sources"),
        Line::from("t               Theme picker (live preview)"),
        Line::from("e               Export manifest (TOML/JSON/TXT)"),
        Line::from("d / Enter       Remove confirmation modal"),
        Line::from("r               Re-sort current view (re-run to rescan)"),
        Line::from("? / q           Toggle help / quit"),
    ];
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}

fn render_theme_modal(frame: &mut Frame, app: &App, area: Rect, selected: usize) {
    let theme = app.theme;
    let popup = centered_rect(42, 9, area);
    frame.render_widget(Clear, popup);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.accent))
        .title(" Theme Picker (live preview) ")
        .style(Style::default().bg(theme.surface));

    let mut lines = Vec::new();
    for (idx, name) in THEME_NAMES.iter().enumerate() {
        let style = if idx == selected {
            Style::default()
                .bg(theme.row_select_bg)
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        let prefix = if idx == selected { "> " } else { "  " };
        lines.push(Line::from(Span::styled(format!("{prefix}{name}"), style)));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Enter: apply   Esc: cancel",
        Style::default().fg(theme.muted),
    )));
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}

fn render_source_modal(frame: &mut Frame, app: &App, area: Rect, selected: usize) {
    let theme = app.theme;
    let popup = centered_rect(44, 11, area);
    frame.render_widget(Clear, popup);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.accent))
        .title(" Source Filter ")
        .style(Style::default().bg(theme.surface));

    let mut lines = Vec::new();
    for (idx, src) in Source::ALL.iter().enumerate() {
        let enabled = app.source_filters.get(src).copied().unwrap_or(true);
        let mark = if enabled { "[x]" } else { "[ ]" };
        let style = if idx == selected {
            Style::default()
                .bg(theme.row_select_bg)
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        lines.push(Line::from(Span::styled(
            format!("{mark} {}", src.label()),
            style,
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Space/Enter: toggle   Esc/q: close",
        Style::default().fg(theme.muted),
    )));
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}

fn render_export_modal(frame: &mut Frame, app: &App, area: Rect, format_idx: usize) {
    let theme = app.theme;
    let popup = centered_rect(48, 8, area);
    frame.render_widget(Clear, popup);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.accent))
        .title(" Export Manifest ")
        .style(Style::default().bg(theme.surface));

    let marked_count = app.marked_packages().len();
    let count = if marked_count == 0 {
        app.visible_indices.len()
    } else {
        marked_count
    };
    let scope = if marked_count == 0 {
        "visible"
    } else {
        "marked"
    };
    let mut fmt_spans = vec![Span::styled("Format: ", Style::default().fg(theme.muted))];
    for (idx, fmt) in ExportFormat::ALL.iter().enumerate() {
        let style = if idx == format_idx {
            Style::default()
                .bg(theme.accent)
                .fg(theme.badge_fg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        fmt_spans.push(Span::styled(format!(" {} ", fmt.label()), style));
        fmt_spans.push(Span::raw(" "));
    }

    let out_name = format!("trashit-manifest.{}", ExportFormat::ALL[format_idx].ext());
    let lines = vec![
        Line::from(Span::styled(
            format!("Scope: {count} {scope} packages"),
            Style::default().fg(theme.text),
        )),
        Line::from(fmt_spans),
        Line::from(Span::styled(
            format!("Output: ./{out_name}"),
            Style::default().fg(theme.muted),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "h/l or Tab: format   Enter: write   Esc: cancel",
            Style::default().fg(theme.muted),
        )),
    ];
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}

fn render_remove_modal(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    commands: &[String],
    warnings: &[String],
    pkg_count: usize,
    total_bytes: u64,
) {
    let theme = app.theme;
    let popup_w = (area.width.saturating_mul(76) / 100)
        .max(40)
        .min(area.width.saturating_sub(2))
        .saturating_sub(2)
        .max(1) as usize;
    let cmd_lines: usize = commands
        .iter()
        .map(|c| (c.chars().count() + 4).div_ceil(popup_w).max(1))
        .sum();
    let shown_warnings = warnings.len().min(6);
    let extra_warnings = usize::from(warnings.len() > 6);
    let height = (cmd_lines + shown_warnings + extra_warnings + 8)
        .min(area.height.saturating_sub(2) as usize)
        .min(28) as u16;
    let popup = centered_rect(76, height, area);
    frame.render_widget(Clear, popup);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.danger))
        .title(format!(
            " Remove {pkg_count} pkg(s) - reclaim {} ",
            format_size(total_bytes)
        ))
        .style(Style::default().bg(theme.surface));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(inner);

    let mut lines = vec![Line::from(Span::styled(
        "Commands to emit / run:",
        Style::default()
            .fg(theme.muted)
            .add_modifier(Modifier::BOLD),
    ))];
    for cmd in commands {
        lines.push(Line::from(Span::styled(
            format!("  $ {}", sanitize_terminal(cmd)),
            Style::default().fg(theme.text),
        )));
    }
    if !warnings.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Reverse-dependency warnings:",
            Style::default().fg(theme.warn).add_modifier(Modifier::BOLD),
        )));
        for w in warnings.iter().take(6) {
            lines.push(Line::from(Span::styled(
                format!("  ! {}", sanitize_terminal(w)),
                Style::default().fg(theme.warn),
            )));
        }
        if warnings.len() > 6 {
            lines.push(Line::from(Span::styled(
                format!("  ...and {} more", warnings.len() - 6),
                Style::default().fg(theme.muted),
            )));
        }
    }
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Left)
            .wrap(Wrap { trim: false }),
        sections[0],
    );

    let actions = Line::from(vec![
        Span::styled(
            "[Enter/y]",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" emit & copy   ", Style::default().fg(theme.text)),
        Span::styled(
            "[x]",
            Style::default()
                .fg(theme.danger)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" execute interactively   ", Style::default().fg(theme.text)),
        Span::styled("[Esc/n]", Style::default().fg(theme.muted)),
        Span::styled(" cancel", Style::default().fg(theme.muted)),
    ]);
    frame.render_widget(Paragraph::new(actions), sections[1]);
}
