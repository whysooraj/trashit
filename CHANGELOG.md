# Changelog

All notable changes to `trashit` are documented in this file.

## [1.0.0] - 2026-12-29

### Added
- Multi-source modular scanner architecture (`src/scanners/`): Native pacman, AUR (`pacman -Qqm`), Flatpak, Cargo, pipx, npm, and AppImage.
- Bucket classification (`GUI`, `CLI`, `Infra`) using desktop entries, binary paths, and source metadata.
- Zero-daemon shell history usage heuristics (`src/usage.rs`) supporting zsh (including `EXTENDED_HISTORY`), bash, fish, and custom history paths, with `--no-history` and config opt-out.
- Persistent XDG configuration (`~/.config/trashit/config.toml`) and atomic user state (`~/.local/share/trashit/state.toml`) for pinned and hidden packages.
- Interactive `ratatui` TUI with 6 tabs (`All`, `GUI`, `CLI`, `Infra`, `Pinned`, `Marked`), 7 sort modes, live search, source filter modal, multi-select with undo, pin toggle, manifest export modal, help modal, expiring status toasts, and responsive inspector sidebar.
- 5 built-in themes (`obsidian`, `amber`, `nord`, `catppuccin`, `mono`) with live preview in the theme picker.
- Two-step removal flow with POSIX single-quote escaped commands, reverse-dependency warnings, clipboard copy (`wl-copy`/`xclip`), and opt-in interactive execution after terminal teardown.
- Scriptable CLI subcommands: `scan`, `export`, `sources`, `config` (`init`/`path`/`show`), `doctor`, and `remove-cmd`.
- GitHub Actions CI (`ci.yml`) and release (`release.yml`) workflows, Arch Linux `packaging/PKGBUILD`, and architecture/security documentation.
