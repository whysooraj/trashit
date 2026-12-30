# Security Policy

## Threat Model

`trashit` runs locally with the invoking user's permissions. It inspects installed package metadata, optional local shell history files, and user-managed configuration/state files. It does not listen on any network port, run a background daemon, or transmit telemetry.

Primary risks this project defends against:

1. **Command injection in generated removal commands**: Package names, Flatpak application IDs, and AppImage file paths come from local package managers or user-writable directories and may contain spaces, quotes, shell metacharacters, or unusual characters.
2. **Accidental or silent destructive actions**: Removing system packages or breaking reverse dependencies without review.
3. **State file corruption**: Interrupted writes truncating pinned or hidden package records.
4. **Unwanted shell history exposure**: Reading command history when the user does not want usage heuristics enabled.

## Guarantees and Controls

### Shell Escaping and Option Handling
- All package identifiers and paths interpolated into removal commands are passed through `shell_escape_arg` in `src/model.rs`, using POSIX single-quote escaping (`'` -> `'\''`).
- Generated commands are printed for review or copied to the clipboard by default.

### No Blind Privilege Escalation
- `trashit` never invokes `sudo` during scanning, diagnostics, export, or startup.
- Package removal is strictly user-initiated and two-step inside the TUI: pressing `d`/`Enter` opens a confirmation modal displaying the exact commands and reverse-dependency warnings (`required_by`, `optional_for`). Pressing `y`/`Enter` emits and copies commands without executing them; interactive execution requires explicitly pressing `x`, which runs only after terminal restoration.

### Atomic State Writes
- User state (`~/.local/share/trashit/state.toml`) is written to a temporary file in the same directory, synced to disk, and renamed into place. A crash or partial write cannot corrupt existing pinned package records.

### Read-Only Scanning and Opt-In History Privacy
- Scanners only invoke read-only listing/query subcommands (`pacman -Qq*`, `pacman -Qi`, `pacman -Ql`, `flatpak list`, `cargo install --list`, `pipx list --json`, `npm list -g`) and read local file metadata.
- Shell history parsing (`src/usage.rs`) reads only local files (`~/.zsh_history`, `~/.bash_history`, `~/.local/share/fish/fish_history`, and any user-configured `custom_history_paths`) in memory and stores only aggregate hit counts and optional last-seen timestamps. History contents are never written to disk, exported, or sent anywhere.
- Disable history scanning per run with `--no-history` or permanently via `track_shell_history = false` in `~/.config/trashit/config.toml`.

## Reporting a Vulnerability

If you find a security issue (command injection, unsafe file handling, privilege escalation, or terminal escape injection):

1. Do not open a public issue with a working exploit against unpatched releases.
2. Report it privately using GitHub Security Advisories at `https://github.com/whysooraj/trashit/security/advisories/new`.
3. Include the `trashit` version, OS/package manager environment, minimal reproduction steps, and affected file/line if known.

Fixes will be prioritized ahead of feature work and released with a corresponding changelog entry and regression test.
