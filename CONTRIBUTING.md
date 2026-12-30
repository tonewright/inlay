# Contributing to Inlay

**Contributor guide · 2026-12-26.** Run the core checks with Rust and Python. Extended checks require additional tools.

Follow the [code of conduct](https://github.com/tonewright/.github/blob/main/CODE_OF_CONDUCT.md). Report sensitive issues through [security reporting](SECURITY.md).
See the [release policy](RELEASING.md) for the minimum Rust version and compatibility checks.

## Start here

Check [the library scope](docs/BOUNDARIES.md) and [find the relevant guide](DECISIONS.md).
Use rustup to select the pinned toolchain. Read the [repository rules](CLAUDE.md) before editing.

Keep one change on a branch. If you need isolation, run `git worktree add -b docs/topic ../inlay-topic HEAD`
from the repository root with a descriptive branch name. A clean checkout must build and run the synthetic tests alone.

For a GLB issue, show the smallest Rust example with synthetic data. Include the error and JSON
path, revision, Rust version, features, OS and CPU architecture. For a slowdown, add input size,
record stride, release settings and timing method.

## Verification

Run the focused test as you work. For example, `cargo test --locked rejects_aliases` exercises shared storage checks.
Before handing off a change, run the applicable checks from the root.
For sample downloads or release notes, run `python -m unittest discover -s tools -p "test_*.py"`.
These tests run offline. Preview the current version with `python tools/release.py`.

Set `RUSTDOCFLAGS` with `export RUSTDOCFLAGS="-D warnings"` in Bash or `$env:RUSTDOCFLAGS = "-D warnings"`
in PowerShell. Use these commands on Linux, Windows and macOS.

```sh
cargo clippy --locked -p inlay --all-targets -- -D warnings
cargo test --locked -p inlay
cargo test --locked -p inlay --no-default-features
cargo doc --locked -p inlay --no-deps --lib
cargo build --locked -p inlay --release
cargo run --locked --example workflows
python tools/package.py
git diff --check
```

`cargo test` includes the public examples. Open `target/doc/inlay/index.html` to review the generated API. The **package** job in **Check Inlay** uploads the [release preview](RELEASING.md#release-assets), including offline Rustdoc, and verifies the downloaded files.
Use `cargo package --locked --allow-dirty --list` for a preliminary file check before committing. Run `python tools/package.py` from a clean checkout after committing. Compare the file list
with the [package boundary](docs/BOUNDARIES.md#what-ships).

Review the [dependency audit](docs/DEPENDENCIES.md) before adding a crate or changing its features.
Install `cargo-deny` separately for dependency changes. Run `cargo deny --locked check licenses advisories sources bans`.
The [workflow](.github/workflows/check.yml) also runs this check on a schedule. Keep the Cargo lockfile under version control.

## Extended verification

1. Install the matching LLVM tools with `rustup component add llvm-tools-preview`.
2. Run `python tools/coverage.py` with Python 3.10 or later. It checks at least 88% line coverage overall and 95% in `src/bin/mod.rs` across unit and integration tests. See `target/coverage/summary.json`. Separate test files and doctests are excluded.
3. Install the pinned validator with `npm ci --ignore-scripts --prefix .github/validator` using Node 22.
4. Generate the example files with `cargo run --locked --example triangle -- target/validator`.
5. Run `node .github/validator/check.cjs target/validator`. Expect three files with zero warnings and errors.
6. Set `INLAY_CASES=10000` and run `cargo test --locked --release -p inlay --test generated` to exercise 10,000 layouts and 40,000 deterministic byte mutations. Reproduce failures using the reported seed.
7. Follow [performance measurements](docs/PERFORMANCE.md) for changes to storage or decoding. CI records timings separately from correctness checks.

CI archives LLVM summaries and LCOV data under `line-coverage`. Set `COVERAGE_BASE` to a local Git revision
to check modified executable lines in `src`. CI compares a push to its prior tip and a pull request to its base. Changes with at least 20 executable
lines require 80% changed-line coverage. Review the uncovered list in `target/coverage/changed.json`.
To compare the same generated cases with gltf-rs, run `cargo test --locked --release --manifest-path tools/comparison/Cargo.toml --test generated`.

Use the [round-trip guide](docs/ROUNDTRIP.md) to compare output with gltf-rs and Blender.
CI runs both checks separately from `cargo test`. Record any output differences. Dependabot proposes Cargo, validator and workflow updates for manual review.
Update the root, fuzz and comparison lockfiles together when shared dependencies change.

## Coverage-guided testing on Linux

1. Install the harness tool with `cargo install cargo-fuzz --locked --version 0.13.2`.
2. Install the nightly toolchain with `rustup toolchain install nightly-2026-10-05 --profile minimal`.
3. Generate inputs with `cargo run --locked --example triangle -- target/seeds`.
4. Run `cargo +nightly-2026-10-05 fuzz run roundtrip target/seeds -- -max_total_time=180 -max_len=65536 -timeout=10`.
5. Check that the run ends without a failure. Minimize any failure in `fuzz/artifacts` and add a synthetic regression before fixing it.

The target checks no-op byte identity, JSON changes, geometry-reader parity and accepted position edits. CI runs a short
exercise on changes and a longer one weekly. Keep the seed directory separate from the validator outputs.

## Commits

Use one commit for one complete change. Write a present-tense Conventional Commit subject of at most 72 characters.
Use `feat`, `fix`, `perf`, `refactor`, `docs`, `test`, `build`, `ci`, `chore` or `revert`. An optional scope names
a subject. Leave the product name and `!` out. Explain the cause, alternatives, measurements and omissions in the body.

Use a `Release-note` trailer for a consumer-facing feature, fix or performance change. Write one sentence of at most
140 characters, or `none` for an unreleased internal step. Use `Bug`, `Finding`, `Issue`, `Regressed-by` and `Bumps`
when relevant. End with `Reviewed` naming the reviews actually completed. Never claim an independent review that
has not happened. Include limitations in the pull request.

## License

Contributions to Inlay are under [GPL-3.0-or-later](LICENSE). Retain notices for reused work. Provide the original
project, revision and applicable terms when proposing a migration. Keep private reference files out of submissions.
