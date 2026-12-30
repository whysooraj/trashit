# Architecture

`trashit` is built around a small, dependency-light pipeline designed to stay maintainable over years of package manager churn. Each layer communicates through plain data types defined in `src/model.rs`.

## Data Flow

```mermaid
flowchart LR
    subgraph Scanners["src/scanners/"]
        pacman["pacman (Native / AUR)"]
        flatpak["flatpak"]
        cargo["cargo"]
        pipx["pipx"]
        npm["npm"]
        appimage["appimage"]
    end

    usage["src/usage.rs\n(shell history parser)"]
    config["src/config.rs\n(config.toml)"]
    state["src/state.rs\n(state.toml)"]

    enrich["scan_enabled()\nenrichment & status"]
    model["src/model.rs\nPackage / Source / Bucket\nTrashitError / shell_escape_arg"]

    cli["src/cli.rs\n(scan / export / sources\nconfig / doctor / remove-cmd)"]
    tui["src/tui/\n(ratatui app, themes,\nwidgets, input)"]

    pacman --> enrich
    flatpak --> enrich
    cargo --> enrich
    pipx --> enrich
    npm --> enrich
    appimage --> enrich
    usage --> enrich
    config --> enrich
    state --> enrich

    enrich --> model
    model --> cli
    model --> tui
    tui -. "pin / hide" .-> state
```

## Module Responsibilities

- `src/model.rs`: Core domain types (`Source`, `Bucket`, `UsageStats`, `Package`, `TrashitError`), the `Scanner` trait, size/age formatting helpers, POSIX `shell_escape_arg`, and `build_remove_commands`.
- `src/config.rs`: Loads and initializes user configuration (`config.toml`) via `directories::ProjectDirs`. Controls theme, default sort, enabled sources, history tracking, custom history paths, and optional keybind overrides.
- `src/state.rs`: Persists `pinned_packages` and `hidden_packages` in `state.toml` using atomic temp-file writes followed by rename.
- `src/usage.rs`: Zero-daemon, opt-in parser for zsh, bash, and fish history files (plus configured custom paths). Extracts invocation counts and optional timestamps while tolerating missing files and invalid UTF-8.
- `src/scanners/`: One module per package ecosystem, plus `mod.rs` orchestration (`all_scanners()`, `scan_enabled()`). Returns both enriched packages and per-source status diagnostics (`available`, `count`, `error`).
- `src/tui/`: Interactive `ratatui` interface split into `theme.rs`, `widgets.rs`, `app.rs`, `ui.rs`, `input.rs`, and `mod.rs`. Returns a `TuiOutcome` (`Quit`, `EmitCommand`, or `ExecuteCommand`) to `main.rs` so terminal teardown always completes before printing or running anything.
- `src/cli.rs`: `clap` derive definitions and non-interactive output formatters (`table`, `json`, `csv`, `plain`, `toml`, `txt`).
- `src/main.rs`: Minimal entry point wiring config, state, usage, scanners, CLI dispatch, and `TuiOutcome` handling.

## Core Invariants

1. **Read-only scanning**: Scanners only inspect local metadata and files. Missing binaries or malformed lines never crash the scan.
2. **No silent privilege escalation**: `trashit` never invokes `sudo` automatically. Removal commands are emitted for review or executed only after explicit interactive confirmation inside the TUI and terminal restoration.
3. **Injection-safe command generation**: Every package name or path passed into a removal command goes through `shell_escape_arg` (POSIX single-quote escaping).
4. **Atomic user state**: `state.toml` is written to a temporary file in the same directory and renamed into place.
5. **No daemon, no network**: Usage heuristics read local shell history files directly and can be disabled with `track_shell_history = false` or `--no-history`.
6. **Zero scanner-to-UI coupling**: Scanners never import `ratatui`, `crossterm`, or `clap`.

## Adding a New Scanner

1. Add a new `Source` variant in `src/model.rs` and corresponding config flag in `src/config.rs`.
2. Create `src/scanners/<name>.rs` implementing:
   - `fn source(&self) -> Source`
   - `fn is_available(&self) -> bool`
   - `fn scan(&self) -> Result<Vec<Package>, TrashitError>`
3. Populate `binary_names`, `size_bytes`, `bucket`, and `remove_cmd_arg` (passed through `shell_escape_arg` when building commands).
4. Register the implementation in `all_scanners()` in `src/scanners/mod.rs`.
5. Add inline-fixture unit tests covering typical output, empty output, and malformed entries.

## Config and State Paths

Paths are resolved with `directories::ProjectDirs` (XDG-compliant on Linux):

| File | Default Linux Path | Purpose |
| --- | --- | --- |
| Config | `~/.config/trashit/config.toml` | Theme, sort order, enabled sources, history settings, keybinds |
| State | `~/.local/share/trashit/state.toml` | Pinned and hidden package sets |
