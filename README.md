# Inlay

**Status — built · 2026-12-25.** A private Rust library for reading, building and editing glTF 2.0 binary files (GLB). The API is experimental.

Inlay edits positions, joint palettes and skin weights while preserving vertex order and unrelated attributes.
It accepts byte slices and can write directly to a buffered sink. The caller chooses the mesh and owns file access.

## Start here

Run `cargo run --locked --example workflows` with Rust 1.95.0. The [example](examples/workflows.rs) builds a
skinned triangle and checks six operations in memory. It reads positions and indices, reads custom IDs,
edits positions, appends a morph, renames a mesh and streams an edit with explicit limits.
Use `cargo run --locked --example triangle -- target/triangle` to inspect three actual GLBs.

| Choose Inlay for | Choose [gltf-rs](https://docs.rs/gltf/1.4.1/gltf/) for |
| --- | --- |
| A GLB with one embedded buffer | A general glTF loader, including JSON files and external resources |
| Checked edits to dense XYZ with byte preservation outside the edit | A typed scene graph, materials, cameras and texture traversal |
| Reading custom vertex IDs, extracting sparse changes and appending position morphs | Importing images and resolving buffers from disk |
| Writing to a caller-owned sink and controlling decode limits | Integrating a general-purpose asset loading pipeline |

Version 0.8 adds [reusable geometry checks, paired rows and typed animation tracks](docs/STREAMS.md).
Builders can transfer storage tables with `Bin::finish`. Update `Channel` literals and patterns for its new `sampler` field.
Version 0.7 introduced [checked row transforms, streaming and animation channels](docs/VALIDATION.md#import-and-row-editing-in-07),
[direct skin output](docs/SKIN.md) and opt-in compact sparse morphs. The 0.6 API remains available.
The library and its tests have no gltf-rs dependency. Only the standalone comparison workspace uses it.
For projects on 0.4, version 0.5 changed builder and error APIs. Read the [migration guide](docs/VALIDATION.md#upgrading-from-04)
and [changelog](CHANGELOG.md) before updating. For files from other authors, bound input length and use
`Parsed::of_with_limits` followed by `validate`. A full glTF schema check is separate.

## Benchmarks against gltf-rs

The recorded comparison uses Inlay 0.8 and gltf-rs 1.4.1 on a 2.78 MB GLB with 60,000 vertices, 32-byte records and ten sparse targets.
Times are medians of five runs of 15 alternating batches on a shared Windows i9-13900KF pinned to one logical CPU with Rust 1.95. Lower is faster.

| Operation | Inlay (µs) | gltf-rs (µs) | gltf-rs time / Inlay time |
| --- | ---: | ---: | ---: |
| Parse editable JSON and rename a mesh | 3.85 | 8.59 | 2.23× |
| Open and read positions | 80.33 | 370.63 | 4.61× |
| Read positions from an existing index | 71.48 | 359.08 | 5.02× |
| Read triangle indices | 26.21 | 95.69 | 3.65× |
| Expand a sparse morph | 25.65 | 301.24 | 11.74× |
| Assemble a GLB in a new vector | 464.85 | 465.95 | 1.00× |
| Assemble into a reused vector | 81.61 | 82.06 | 1.01× |
| Prepare and wrap an owned BIN | 751.14 | 1267.15 | 1.69× |

The rename uses `Editable` and a typed gltf-rs document. It excludes serialization. Geometry reads use
`GeometryReader`. Borrowed chunk assembly was close overall and gltf-rs won some trials.
Use `glb::Frame` for slices or a buffered sink. For an owned BIN, reserve the final GLB length
before filling it. `glb::wrap_bin` then frames the payload in place with zero additional allocations.

A separate 0.4 read-only comparison collected the same mesh names from this fixture in 2.76 µs with
`Metadata`, 8.25 µs with gltf-rs and 13.68 µs with ugltf 0.0.1-beta. The parsers build different
representations. See the [benchmark record](docs/BENCHMARKS.md) for other sizes and tradeoffs.

## Lift a mesh by ten centimetres

The mesh uses metres in its local frame. Mesh indices start at zero. An edit affects every instance of the selected mesh.

```rust
use inlay::{Parsed, ReadError};

fn lift(source: &[u8], mesh: usize) -> Result<Vec<u8>, ReadError> {
    let model = Parsed::validated(source)?;
    let mut points = model.positions(mesh)?;
    for point in &mut points {
        point[1] += 0.1;
    }
    model.positions_to_bytes(mesh, &points)
}
```

| Task | API |
| --- | --- |
| List names without loading binary data | `Metadata::read`, `Metadata::of` |
| Extract ordered geometry without building the editable JSON tree | `GeometryReader::of`, `positions`, `attribute`, `triangle_indices`, `morph_positions` |
| Check core storage and geometry | `Parsed::validated`, `Parsed::validate`, `Parsed::validate_storage` |
| Read ordered scene facts | `nodes`, `mesh_names`, `instances`, `primitives`, `skin_joints`, `mesh_weights` |
| Decode mesh data | `attribute_f32`, `triangle_indices`, `influence_set`, `inverse_bind_matrices` |
| Read or append morphs | `target_names`, `morph_positions`, `Accessor::moved`, `append_position_morph` |
| Edit arbitrary JSON while borrowing the BIN | `Editable::of`, `document_mut`, `write_to` |
| Turn an owned BIN vector into a GLB | `glb::wrap_bin` with capacity from `glb::length` |
| Assemble pre-encoded JSON and BIN | `glb::Frame::new`, `slices`, `assemble_into`, `to_vec` |
| Stream to a writer | `Parsed::write_to`, `Parsed::write_positions` |
| Inspect or assemble a binary model | `Parsed::of`, `Parsed::built`, `Bin`, `glb::write` |
| Read packed, strided, normalized or sparse data | `Parsed::accessor`, `Parsed::attribute`, `Accessor::floats`, `Accessor::integers` |
| Read a custom vertex identity stream | `Parsed::vertex_ids` with the caller's semantic name |
| Verify exclusive storage or compare a proposed edit | `Parsed::check_position_edit`, `Parsed::check_position_changes` |
| Change dense float32 positions | `Parsed::positions`, `Parsed::with_positions` |

Unmodified files round-trip byte for byte. Edited files preserve unrelated binary data. Updating bounds can reserialize JSON.
Read the [format contract](docs/FORMAT.md) before relying on file hashes or accepting untrusted input.

See the [validation and migration guide](docs/VALIDATION.md), [performance notes](docs/PERFORMANCE.md)
and [runnable triangle example](examples/triangle.rs). Inlay checks core binary geometry. Keep a full schema
validator for materials, extensions and other glTF features outside that scope.

## Measure your workload

Run `cargo bench --locked --bench geometry` for native workloads.
Run `cargo bench --manifest-path tools/comparison/Cargo.toml --locked --bench geometry` for checked comparisons with gltf-rs 1.4.1.
Run `cargo bench --locked --bench allocations` separately for allocation counts, total allocated bytes and peak
live heap. See [measurements and limitations](docs/PERFORMANCE.md).

## Build and integrate

Use the pinned Rust toolchain on little-endian Windows, Linux or macOS. Run `cargo test --locked` from a clean checkout.
A consumer with read access to this repository can pin a reviewed revision in its Cargo manifest.

```toml
[dependencies]
inlay = { git = "https://github.com/tonewright/inlay", rev = "<full commit SHA>" }
```

The default `editable` feature provides a sonic-rs JSON tree. Set `default-features = false` to leave
it out. Checked geometry edits and the existing serde_json `Parsed` API work in either configuration.

Keep one revision across direct and transitive consumers. Check with `cargo tree --locked -i inlay`.
See [ownership](docs/BOUNDARIES.md), [roadmap](https://github.com/tonewright/inlay/blob/main/ROADMAP.md), [contributing](https://github.com/tonewright/inlay/blob/main/CONTRIBUTING.md) and [provenance](docs/PROVENANCE.md).

[GPL-3.0-or-later](LICENSE). No game or author assets are included.
