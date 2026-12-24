# Contributing to Inlay

**Status — built · 2026-12-24.** Use this guide for changes to the Rust library and synthetic regression tests.

## Start here

Read [the repository rules](CLAUDE.md) and [ownership boundaries](docs/BOUNDARIES.md).
Search [the index](DECISIONS.md) for the area you are changing. A standard Rust installation with rustup selects the
pinned toolchain. Consumer checkouts are optional.

Keep one change on a branch. If you need isolation, run `git worktree add -b codex/topic ../inlay-topic HEAD`
from the repository root with a descriptive branch name. A clean checkout must build and run the synthetic tests alone.

## Verification

Run the focused test as you work. For example, `cargo test --locked rejects_aliases` exercises shared storage checks.
Before handing off a change, run the applicable checks from the root.

Set `RUSTDOCFLAGS` with `export RUSTDOCFLAGS="-D warnings"` in Bash or `$env:RUSTDOCFLAGS = "-D warnings"`
in PowerShell. Use these commands on both Linux and Windows.

```sh
cargo clippy --locked -p inlay --all-targets -- -D warnings
cargo test --locked -p inlay
cargo doc --locked -p inlay --no-deps --lib
cargo build --locked -p inlay --release
cargo package --locked --list
git diff --check
```

`cargo test` includes the public examples. Open `target/doc/inlay/index.html` to review the generated API.
Use `cargo package --locked --allow-dirty --list` when reviewing an uncommitted change. Compare the file list
with the [package boundary](docs/BOUNDARIES.md#what-ships).

Review the [dependency audit](docs/DEPENDENCIES.md) before adding a crate or changing its features.
Install `cargo-deny` separately for dependency changes. Run `cargo deny --locked check licenses advisories sources bans`.
The [workflow](.github/workflows/check.yml) also runs this check on a schedule. Keep the Cargo lockfile under version control.
For a consumer-facing change, repeat the [interoperability checks](docs/ROUNDTRIP.md) when the host is available.
Record revisions, differences in serialized output and any unverified behavior.

## Commits

Use one commit for one complete change. Write a present-tense Conventional Commit subject of at most 72 characters.
Use `feat`, `fix`, `perf`, `refactor`, `docs`, `test`, `build`, `ci`, `chore` or `revert`. An optional scope names
a subject. Leave the product name and `!` out. Explain the cause, alternatives, measurements and omissions in the body.

Use a `Release-note` trailer for a consumer-facing feature, fix or performance change. Write one sentence of at most
140 characters, or `none` for an unreleased internal step. Use `Bug`, `Finding`, `Issue`, `Regressed-by` and `Bumps`
when relevant. End with `Reviewed` naming the reviews actually completed. Never claim an independent review that
has not happened. Include limitations in the [pull request](.github/pull_request_template.md).

## License

Contributions to Inlay are under [GPL-3.0-or-later](LICENSE). Retain notices for reused work. Provide the original
project, revision and applicable terms when proposing a migration. Keep private reference files out of submissions.
