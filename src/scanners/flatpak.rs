use crate::model::{parse_size_bytes, Bucket, Package, Scanner, Source, TrashitError, UsageStats};
use crate::scanners::{command_exists, has_control_chars, run_cmd};

pub struct FlatpakScanner;

impl Scanner for FlatpakScanner {
    fn source(&self) -> Source {
        Source::Flatpak
    }

    fn is_available(&self) -> bool {
        command_exists("flatpak")
    }

    fn scan(&self) -> Result<Vec<Package>, TrashitError> {
        let raw = run_cmd(
            "flatpak",
            &["list", "--app", "--columns=application,name,size,version"],
        )?;
        Ok(parse_flatpak_list(&raw))
    }
}

pub fn parse_flatpak_list(raw: &str) -> Vec<Package> {
    raw.lines()
        .filter_map(|line| {
            let line = line.trim_end();
            if line.is_empty() {
                return None;
            }
            let mut cols = line.split('\t');
            let app_id = cols.next()?.trim();
            if app_id.is_empty() || app_id.starts_with('-') || has_control_chars(app_id) {
                return None;
            }
            let display = cols.next().unwrap_or(app_id).trim();
            let size_str = cols
                .next()
                .unwrap_or("0")
                .trim()
                .trim_start_matches(['<', '~', ' ']);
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
                install_epoch: None,
                required_by: Vec::new(),
                optional_for: Vec::new(),
                binary_names: Vec::new(),
                source: Source::Flatpak,
                bucket: Bucket::Gui,
                usage: UsageStats::default(),
                pinned: false,
                remove_cmd_arg: app_id.to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flatpak_tsv_output() {
        let raw = "\
org.mozilla.firefox\tFirefox\t285.4\u{00a0}MB\t134.0
com.slack.Slack\t\t1.1 GB\t4.41.97
org.tiny.App\tTiny\t< 1 kB\t0.1

";
        let pkgs = parse_flatpak_list(raw);
        assert_eq!(pkgs.len(), 3);

        assert_eq!(pkgs[2].name, "org.tiny.App");
        assert_eq!(pkgs[2].size_bytes, 1_000);

        assert_eq!(pkgs[0].name, "org.mozilla.firefox");
        assert_eq!(pkgs[0].display_name, "Firefox");
        assert_eq!(pkgs[0].size_bytes, 285_400_000);
        assert_eq!(pkgs[0].version, "134.0");
        assert_eq!(pkgs[0].source, Source::Flatpak);
        assert_eq!(pkgs[0].bucket, Bucket::Gui);
        assert_eq!(pkgs[0].remove_cmd_arg, "org.mozilla.firefox");

        assert_eq!(pkgs[1].name, "com.slack.Slack");
        assert_eq!(pkgs[1].display_name, "com.slack.Slack");
        assert_eq!(pkgs[1].size_bytes, 1_100_000_000);
    }
}
