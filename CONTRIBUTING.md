# Contributing

Contributions to `trashit` should stay small, well-tested, and free of unnecessary dependencies.

## Local Checks

Run the same checks enforced by CI before opening a pull request:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

## Pull Request Expectations

- Keep changes scoped to a single concern.
- Add unit tests with inline fixtures for any new parser, formatter, or state transition.
- Do not introduce network calls, background daemons, or silent privileged operations.
- Escape every generated shell argument through `shell_escape_arg` in `src/model.rs`.
- Keep documentation, commit messages, and code comments concise and free of emojis.

## Adding a Scanner

1. Add a variant to `Source` in `src/model.rs` (with label, color tag, and serde/display handling) and add a matching toggle in `Config` (`src/config.rs`).
2. Create `src/scanners/<name>.rs` implementing the `Scanner` trait (`source`, `is_available`, `scan`).
3. Return `Ok(Vec<Package>)` gracefully when the tool is absent or output is partially malformed. Never panic on unexpected stdout/stderr.
4. Register the scanner in `all_scanners()` inside `src/scanners/mod.rs`.
5. Include unit tests covering realistic fixture output and edge cases (empty output, missing fields, special characters in names or paths).
6. Update `trashit doctor` in `src/cli.rs` if the new source relies on a binary worth diagnosing.
