# Working in Inlay

**Status — built · 2026-12-24.** This is the shared guide for people and agents working in this repository.

## Start with the subject

1. Read the task and inspect the working tree. Preserve other people's changes.
2. Search [DECISIONS.md](DECISIONS.md) for the subject. Read the relevant docs before changing a contract.
3. Check [project boundaries](docs/BOUNDARIES.md) and find the existing implementation and tests. Search the relevant records before investigating a known failure.
4. Work on one feature or defect at a time. For concurrent work, use separate Git worktrees and keep build products inside each checkout. Never clear another job's files.

These rules adapt Cadenza's guide to a standalone Cargo workspace. When touching a host repository, follow its own agent guide, review process and worktree manager there. Inlay has no dependency on a host checkout or its automation.

## Design and ownership

- Fix the root cause in its owning module. Label a mitigation and record what remains open. Compare alternatives by the same criteria. Keep defaults and diagnostics understandable to authors.
- Keep the library independent of every consumer. Operate on bytes and caller-selected indices. Preserve unrelated attributes and document rejection behavior for unsupported layouts.
- One subject has one implementation. Find it before adding another. Replace superseded paths together with their callers. A second language calls the owner or consumes its output. Share a tested fixture where representations must agree.
- Keep authoring rules, game semantics, scene names and coordinate conversion in consumers. Require a second example before generalizing a host convention.
- Measure allocations, binary size, vertex order and byte preservation. Explain tolerances and tradeoffs.
- Use synthetic inputs in this repository. Exercise real assets only in authorized consumer tests.

## Code

- Treat little-endian Linux and Windows as first-class library targets. Keep the public API free of filesystem, native graphics and host types.
- Keep one crate per subject. Split by responsibility before 5,000 production lines. Keep each code file, tests included, at or below 500 lines. Count code without comments and blanks. No module cycles or catch-all modules named `common`, `utils`, `helpers` or `misc`.
- Keep profiles, shared dependency versions and the lockfile at the workspace root. Use the pinned toolchain everywhere. Never run `cargo fmt`. Match the surrounding hand formatting.
- Keep one version per dependency where possible. [deny.toml](deny.toml) lists the exact transitive exceptions and their causes. Remove exceptions as dependencies converge. Record duplicate versions before and after a dependency bump. Never silently relax source or license checks.
- Document public types, functions and methods with Rustdoc. Start with the caller-visible result. Link related operations and types. Give a runnable example and explain errors, side effects and units where relevant. Include `# Panics` and `# Safety` when applicable. Follow the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/documentation.html).
- Private code, internal interfaces, helpers and tests have no explanatory comments. The sole exception is an obscure invariant, numeric tolerance, host quirk or regression hazard that the code cannot express. Give its cause briefly. Keep history and alternatives in the commit.
- Use glTF field names in diagnostics. Identify the offending view, accessor or constraint where possible.
- Inlay code is [GPL-3.0-or-later](LICENSE). Preserve upstream notices and provenance when moving code. Keep third-party assets and local build evidence outside Git.

## Tests and reviews

- Work quickly with the smallest relevant test. Fix review findings, update documentation, then run the [complete package checks](CONTRIBUTING.md#verification) once. Run affected packages by name. Avoid blanket workspace passes.
- Each test establishes a distinct behavior or failure boundary. Extend an existing claim before adding another. Remove duplicate assertions, tests of dependencies, implementation details and checks that only prove absence of a panic.
- Never assert measured elapsed time. Count operations or inject a clock. Report timings in a separate benchmark. Use synthetic data in memory when possible. Disk fixtures own a temporary directory in `target/scratch/` and clean it up. Keep private meshes, personal paths, logs, dumps, archives and captures out of Git.
- Review substantial changes independently for code, architecture and performance once a working diff exists. Use separate reviewers where available. Review small changes in place. Markdown-only changes require documentation and link checks. Record actual review coverage honestly and name any pending review.
- Use the [commit rules](CONTRIBUTING.md#commits) and land a coherent change with its tests and documentation. No release, external publication or remote push is implied by a local commit.

## Documentation and records

- Keep guides, subject descriptions, decisions and records distinct. A guide teaches one task. A subject description states current behavior and limits. A decision names alternatives and the chosen boundary. Rewrite a decision where it stands when it changes, keep its number and list what it replaced among its alternatives. No document amends or supersedes another. Append to records and retire obsolete entries whole.
- Open each subject doc with status, date and scope in under 300 characters. Use built, partly built, design or record. Keep prose under 24,000 characters and each document under 200 lines. Keep index entries and glossary rows under 300 characters.
- State each fact in one home and link to it. Update affected docs and their index rows with the code. Define unfamiliar terms on first use. A glossary, when needed, contains only terms, meanings and links to their owners.
- Write guides in the second person and present tense. Number one action per step and say what success looks like. Use exact UI labels in bold and literal commands, values and messages in backticks. Put specialist troubleshooting last.
- Record hard-won, reproducible findings beside the subject or in a focused record indexed in DECISIONS. Include conditions, cause and a check. Search before adding a duplicate. Keep change history in Git, current costs in the subject doc and personal preferences outside the repository.
