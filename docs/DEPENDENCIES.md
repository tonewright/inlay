# Dependency policy

**Status — built · 2026-12-24.** Inlay uses three required crates, one default-enabled optional crate and the Rust standard library. The committed lockfile fixes versions used by CI.

| Crate | Purpose |
| --- | --- |
| `serde` with `derive` | Deserialize the metadata projection while skipping unrelated fields. |
| `serde_json` with `float_roundtrip` | Preserve unmodeled JSON fields and round-trip finite floating point values through the JSON model. |
| `sonic-rs` with `arbitrary_precision` | Provide the `Editable` JSON tree and retain unchanged number tokens. Disabling default features removes this dependency and its extra build cost. |
| `bytemuck` with `min_const_generics` | Cast typed little-endian slices without local unsafe code, including arrays of arbitrary width. |

The library has no host, filesystem, network or graphics dependency. Keep the little-endian check while typed slices
share storage. Run `cargo tree --locked -d` and `cargo deny --locked check licenses advisories sources bans` on dependency
changes. The policy covers Windows MSVC, macOS ARM64 and Linux GNU. Review any new registry, Git source, duplicate or license first.

The derive macros pull in unicode-ident 1.0.27 at build time. Its license requires Unicode-3.0 alongside MIT or
Apache-2.0. The scoped exception in deny.toml applies only to this package version. Recheck it when upgrading.
The Khronos validator is a development tool with a separate npm lockfile under .github/validator.

## Public JSON types

`Parsed` exposes serde_json values for existing geometry integrations. The optional `editable` module
re-exports sonic-rs values, traits and its JSON macro. Use these re-exports when mutating the document.
Treat incompatible changes to these types as public API changes. A wrapper duplicating the full tree API
would add maintenance cost and make arbitrary extras harder to edit. A geometry-only consumer can
disable default features and avoid the second JSON implementation.

## Test tools

The dev dependencies `gltf` 1.4.1 and `allocation-counter` 0.8.1 support differential tests and isolated heap
measurements. They do not enter the consumer dependency graph. Before adding the comparison there were no
duplicates. The development graph now includes `syn` 2.0.119 through `gltf-derive` and 3.0.10 through
`serde_derive`. The production graph still has no duplicate. Recheck with `cargo tree --locked -d` and
`cargo tree --locked -e normal,build -d`.

The separate [fuzz harness](https://github.com/tonewright/inlay/blob/main/fuzz/Cargo.toml) keeps nightly tooling out of the library build. Its
[policy](https://github.com/tonewright/inlay/blob/main/fuzz/deny.toml) adds an exact NCSA exception for libfuzzer-sys 0.4.13, which requires NCSA together
with MIT or Apache-2.0. Audit it with `cargo deny --manifest-path fuzz/Cargo.toml --locked check`.
