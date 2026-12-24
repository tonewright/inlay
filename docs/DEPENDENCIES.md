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
changes. The policy covers Windows MSVC and Linux GNU. Review any new registry, Git source, duplicate or license first.

The derive macros pull in unicode-ident 1.0.27 at build time. Its license requires Unicode-3.0 alongside MIT or
Apache-2.0. The scoped exception in deny.toml applies only to this package version. Recheck it when upgrading.
The Khronos validator is a development tool with a separate npm lockfile under .github/validator.

## Test tools

The dev dependencies `gltf` 1.4.1 and `allocation-counter` 0.8.1 support differential tests and isolated heap
measurements. They do not enter the consumer dependency graph. Before adding the comparison there were no
duplicates. The development graph now includes `syn` 2.0.119 through `gltf-derive` and 3.0.10 through
`serde_derive`. The production graph still has no duplicate. Recheck with `cargo tree --locked -d` and
`cargo tree --locked -e normal,build -d`.

The separate [fuzz harness](../fuzz/Cargo.toml) keeps nightly tooling out of the library build. Its
[policy](../fuzz/deny.toml) adds an exact NCSA exception for libfuzzer-sys 0.4.13, which requires NCSA together
with MIT or Apache-2.0. Audit it with `cargo deny --manifest-path fuzz/Cargo.toml --locked check`.
