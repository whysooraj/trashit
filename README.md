```text
  █████████░ ███████▄     ████░    ▄███████░ ███░ ███░ ███░ █████████░
   ▀▀███▀▀░░ ███░░███░   ▄████▄   ███░░░░░░░ ███░ ███░ ███░  ▀▀███▀▀░░
     ███░    ███████▀░   ██░░██░  ▀██████▄   ████████░ ███░    ███░
     ███░    ███▀███░   ▄██████▄    ▀▀▀▀███░ ███▀▀███░ ███░    ███░
     ███░    ███░▀██▄   ███░░███░ ▄▄▄▄▄▄██▀░ ███░ ███░ ███░    ███░
     ▀▀▀░    ▀▀▀░ ▀▀▀░  ▀▀▀░ ▀▀▀░ ▀▀▀▀▀▀▀▀░  ▀▀▀░ ▀▀▀░ ▀▀▀░    ▀▀▀░
```

# trashit

Package inventory and safe cleanup TUI for Arch and Linux systems.

Explicitly installed software accumulates across pacman, AUR, Flatpak, Cargo, pipx, npm, and AppImage directories. Checking what actually uses disk space, what is still launched, and what depends on a package normally means stitching together half a dozen commands. `trashit` scans all available sources into a single interface, ranks items by size, age, or usage, and generates shell-escaped removal commands without executing blind privileged actions.

## Features

| Area | Details |
| --- | --- |
| Multi-source scanners | Discovers packages from Native pacman, AUR (`pacman -Qqm`), Flatpak, Cargo, pipx, npm, and AppImage directories. Missing tools are skipped cleanly. |
| Bucket classification | Groups entries into `GUI`, `CLI`, and `Infra` using desktop entries, binary paths, and source metadata. |
| Usage heuristics | Reads local shell history (zsh, bash, fish, plus custom paths) to estimate command hit counts and last-seen timestamps. Opt-out via config or `--no-history`. |
| Themes | 5 built-in palettes: `obsidian` (default), `amber`, `nord`, `catppuccin`, and `mono`. Live preview in the theme picker modal. |
| Safe remove flow | Builds POSIX single-quoted removal commands, surfaces reverse-dependency warnings, and lets you emit/copy or explicitly confirm interactive execution after leaving the TUI. |
| Dotfiles export | Exports the current inventory or pinned packages to TOML, JSON, or plain text for reproducible setups. |
| CLI modes | Scriptable subcommands for scanning, exporting, diagnostics, source status, config inspection, and command generation. |

## Installation

### Installer script

`install.sh` fetches the latest release binary, verifies `SHA256SUMS`, and installs atomically into `~/.local/bin` (no `sudo`). It falls back to a local `cargo build --release --locked` if a release asset is unavailable.

```bash
./install.sh
```

Options: `--prefix <dir>` (default `~/.local/bin`), `--from-source`, `--version <tag>`.

The static banner is stored in [assets/banner.txt](assets/banner.txt) and the optional animated glint scene in [assets/glint_trashit.py](assets/glint_trashit.py).

### From source (Cargo)

```bash
git clone https://github.com/whysooraj/trashit.git
cd trashit
cargo install --path . --locked
```

### Arch Linux (PKGBUILD)

A template is provided at [packaging/PKGBUILD](packaging/PKGBUILD). Before publishing or building a tagged release, replace `sha256sums=('SKIP')` with the release tarball checksum.

```bash
cd packaging
makepkg -si
```

### Prebuilt release binary

Download `trashit-x86_64-unknown-linux-gnu` and `SHA256SUMS` from GitHub Releases, verify the checksum, and install:

```bash
sha256sum -c SHA256SUMS
install -Dm755 trashit-x86_64-unknown-linux-gnu ~/.local/bin/trashit
```

Optional runtime tools: `wl-copy` or `xclip` for clipboard copy, and any package manager you want scanned (`flatpak`, `cargo`, `pipx`, `npm`).

## Quick Start

Launch the interactive TUI:

```bash
trashit
```

Scan the largest CLI packages from the terminal:

```bash
trashit scan --bucket cli --sort size --top 15
```

Check which scanners and helper tools are detected:

```bash
trashit doctor
```

## Keybindings

| Key | Action |
| --- | --- |
| `j` / `k`, `Down` / `Up` | Move selection |
| `g` / `G`, `Home` / `End` | Jump to top / bottom |
| `PgUp` / `PgDn` | Scroll by page |
| `Tab` / `Shift-Tab` | Next / previous tab |
| `1` - `6` | Switch tab (`All`, `GUI`, `CLI`, `Infra`, `Pinned`, `Marked`) |
| `s` / `S` | Cycle sort order forward / backward |
| `/` | Live search (matches name, description, binary names, source) |
| `Space` | Toggle mark on selected package |
| `a` | Mark all visible packages |
| `c` | Clear all marks |
| `u` | Undo last mark action |
| `p` | Pin / unpin package (persisted immediately to `state.toml`) |
| `t` | Open theme picker (live preview) |
| `f` | Open source filter modal |
| `e` | Open manifest export modal |
| `d` / `Enter` | Open removal confirmation modal (`y`/`Enter` emits and copies, `x` executes interactively after exit) |
| `r` | Refresh / re-sort view (re-run `trashit` to rescan) |
| `?` | Toggle help modal |
| `q` | Quit |

## CLI Subcommands

Running `trashit` with no subcommand starts the interactive TUI. Global flags `--theme <name>` and `--no-history` apply across modes.

| Command | Description |
| --- | --- |
| `trashit scan` | Print filtered inventory. Supports `--bucket all\|gui\|cli\|infra`, `--source <name>`, `--sort size\|name\|oldest\|newest\|usage\|source`, `--min-size <size>`, `--top <N>`, `--stale-only`, `--format table\|json\|csv\|plain`. |
| `trashit export` | Export inventory or pinned list (`--pinned-only`) as `toml`, `json`, or `txt` (`--format`), to stdout or `-o <path>`. |
| `trashit sources` | Show each supported package manager, availability, package count, total size, and any error. |
| `trashit config init` | Write the default config file to `~/.config/trashit/config.toml` if missing. |
| `trashit config path` | Print the resolved config file path. |
| `trashit config show` | Print the effective configuration. |
| `trashit doctor` | Diagnose detected package managers, shell history files, clipboard tools, and config/state paths. |
| `trashit remove-cmd <pkgs...>` | Print safe, shell-escaped removal commands for specified installed packages. |

## Configuration

Config lives at `~/.config/trashit/config.toml` (resolved via XDG directories). Run `trashit config init` to generate the default file.

Example:

```toml
theme = "obsidian"
default_sort = "size_desc"
track_shell_history = true
custom_history_paths = []
# max_scan_entries = 5000

[enabled_sources]
native = true
aur = true
flatpak = true
cargo = true
pipx = true
npm = true
appimage = true

[keybinds]
# Optional keybind overrides
```

User state (pinned and hidden packages) is stored separately at `~/.local/share/trashit/state.toml`.

## Safety Guarantees

- Never executes blind `sudo` commands or modifies system packages on startup.
- All generated removal commands escape every argument for POSIX single-quoted contexts via `shell_escape_arg`, preventing command injection from unusual package names or paths.
- Removal is two-step: you can emit and copy commands to run manually, or explicitly choose interactive execution (`x`) after the TUI exits and restores the terminal.
- Reverse dependencies (`required_by`, `optional_for`) are displayed in the inspector and removal confirmation modal.
- Persistent state (`state.toml`) is written atomically via temp file and rename so crashes or interrupts cannot truncate pinned package records.

## License

MIT. See [LICENSE](LICENSE).
