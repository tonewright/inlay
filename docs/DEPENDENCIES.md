# Dependency policy

**Status — built · 2026-12-24.** Inlay uses three direct crates and the Rust standard library. The committed lockfile fixes versions used by CI.

| Crate | Purpose |
| --- | --- |
| `serde` with `derive` | Deserialize the metadata projection while skipping unrelated fields. |
| `serde_json` with `float_roundtrip` | Preserve unmodeled JSON fields and round-trip finite floating point values through the JSON model. |
| `bytemuck` with `min_const_generics` | Cast typed little-endian slices without local unsafe code, including arrays of arbitrary width. |

The library has no host, filesystem, network or graphics dependency. Keep the little-endian check while typed slices
share storage. Run `cargo tree --locked -d` and `cargo deny --locked check licenses advisories sources bans` on dependency
changes. The policy covers Windows MSVC and Linux GNU. Review any new registry, Git source, duplicate or license first.

The derive macros pull in unicode-ident 1.0.27 at build time. Its license requires Unicode-3.0 alongside MIT or
Apache-2.0. The scoped exception in deny.toml applies only to this package version. Recheck it when upgrading.
The Khronos validator is a development tool with a separate npm lockfile under .github/validator.
