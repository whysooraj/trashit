## Summary

Describe the problem solved and the minimal change made.

## Verification

- [ ] `cargo fmt --check`
- [ ] `cargo clippy --all-targets -- -D warnings`
- [ ] `cargo test`
- [ ] `cargo build --release`

## Safety Checklist

- [ ] No blind `sudo` or unconfirmed destructive commands introduced.
- [ ] Any generated shell argument uses `shell_escape_arg`.
- [ ] No network calls, background daemons, or telemetry added.
- [ ] No emojis in docs, comments, or commit messages.
