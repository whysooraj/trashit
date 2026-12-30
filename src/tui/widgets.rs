use ratatui::style::{Modifier, Style};
use ratatui::text::Span;

use crate::model::{format_size, Source, UsageStats};
use crate::tui::theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heat {
    Hot,
    Warm,
    Cold,
    Never,
}

impl Heat {
    pub fn label(self) -> &'static str {
        match self {
            Heat::Hot => "hot",
            Heat::Warm => "warm",
            Heat::Cold => "cold",
            Heat::Never => "never",
        }
    }
}

pub fn classify_heat(usage: UsageStats, now_epoch: u64) -> Heat {
    if usage.hits == 0 {
        return Heat::Never;
    }
    const DAY: u64 = 86_400;
    if let Some(last) = usage.last_seen {
        if last > 0 && now_epoch >= last {
            let age = now_epoch - last;
            if age <= 7 * DAY && usage.hits >= 5 {
                return Heat::Hot;
            }
            if age <= 45 * DAY {
                return Heat::Warm;
            }
            return Heat::Cold;
        }
    }
    if usage.hits >= 25 {
        Heat::Hot
    } else if usage.hits >= 5 {
        Heat::Warm
    } else {
        Heat::Cold
    }
}

pub fn heat_span(usage: UsageStats, now_epoch: u64, theme: &Theme) -> Span<'static> {
    let heat = classify_heat(usage, now_epoch);
    let color = match heat {
        Heat::Hot => theme.ok,
        Heat::Warm => theme.accent,
        Heat::Cold => theme.warn,
        Heat::Never => theme.muted,
    };
    let text = if usage.hits == 0 {
        "never".to_string()
    } else {
        format!("{} ({})", heat.label(), usage.hits)
    };
    Span::styled(text, Style::default().fg(color))
}

pub fn size_bar_string(ratio: f64, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let clamped = ratio.clamp(0.0, 1.0);
    let filled = (clamped * width as f64).round() as usize;
    let filled = filled.min(width);
    let empty = width - filled;
    let mut s = String::with_capacity(width * 3);
    for _ in 0..filled {
        s.push('█');
    }
    for _ in 0..empty {
        s.push('░');
    }
    s
}

pub fn size_bar_span(ratio: f64, width: usize, theme: &Theme) -> Span<'static> {
    let bar = size_bar_string(ratio, width);
    let color = if ratio >= 0.45 {
        theme.danger
    } else if ratio >= 0.20 {
        theme.accent_alt
    } else {
        theme.accent
    };
    Span::styled(bar, Style::default().fg(color))
}

pub fn footprint_gauge_spans(
    label: &str,
    used_bytes: u64,
    total_bytes: u64,
    bar_width: usize,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let ratio = if total_bytes == 0 {
        0.0
    } else {
        used_bytes as f64 / total_bytes as f64
    };
    let pct = ratio * 100.0;
    vec![
        Span::styled(
            format!("{label} "),
            Style::default()
                .fg(theme.muted)
                .add_modifier(Modifier::BOLD),
        ),
        size_bar_span(ratio, bar_width, theme),
        Span::styled(
            format!(" {} ({pct:.1}%)", format_size(used_bytes)),
            Style::default().fg(theme.text),
        ),
    ]
}

pub fn source_badge(source: Source, theme: &Theme) -> Span<'static> {
    let tag = match source {
        Source::Native => "NAT",
        Source::Aur => "AUR",
        Source::Flatpak => "FLT",
        Source::Cargo => "CRG",
        Source::Pipx => "PPX",
        Source::Npm => "NPM",
        Source::AppImage => "APP",
    };
    let color = theme.source_color(source);
    Span::styled(
        format!("[{tag}]"),
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_bar_renders_expected_width() {
        assert_eq!(size_bar_string(0.0, 4), "░░░░");
        assert_eq!(size_bar_string(0.5, 4), "██░░");
        assert_eq!(size_bar_string(1.0, 4), "████");
        assert_eq!(size_bar_string(2.0, 4), "████");
    }

    #[test]
    fn classifies_usage_heat() {
        let now = 10_000_000;
        assert_eq!(classify_heat(UsageStats::default(), now), Heat::Never);
        assert_eq!(
            classify_heat(
                UsageStats {
                    hits: 10,
                    last_seen: Some(now - 86_400)
                },
                now
            ),
            Heat::Hot
        );
        assert_eq!(
            classify_heat(
                UsageStats {
                    hits: 2,
                    last_seen: Some(now - 20 * 86_400)
                },
                now
            ),
            Heat::Warm
        );
        assert_eq!(
            classify_heat(
                UsageStats {
                    hits: 1,
                    last_seen: Some(now - 90 * 86_400)
                },
                now
            ),
            Heat::Cold
        );
    }
}
