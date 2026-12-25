# Inlay

**Status — built · 2026-12-25.** Inlay is a Rust library for reading, building and editing glTF 2.0 binary files (GLB). The pre-1.0 API is distributed through Git.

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

Inlay 0.9 streams edits across segmented buffers, compares unchanged bytes without joining them, and checks
mesh-local references before appending. The [finished model guide](docs/FINISHED.md) shows how to write
the same model more than once or lend it to a reader. Existing 0.8 calls remain available.

The library builds independently. Only the standalone comparison workspace uses gltf-rs.
For earlier API changes see the [changelog](CHANGELOG.md). For files from other authors, bound input length and use
`Parsed::of_with_limits` followed by `validate`. A full glTF schema check is separate.

## Benchmarks against gltf-rs

The recorded comparison uses Inlay 0.9 and gltf-rs 1.4.1 on a 2.78 MB GLB with 60,000 vertices, 32-byte records and ten sparse targets.
Times are medians of five runs of 15 alternating batches on a shared Windows i9-13900KF pinned to one logical CPU with Rust 1.95. Lower is faster.

| Operation | Inlay (µs) | gltf-rs (µs) | gltf-rs time / Inlay time |
| --- | ---: | ---: | ---: |
| Parse editable JSON and rename a mesh | 7.11 | 16.73 | 2.35× |
| Open and read positions | 112.49 | 479.03 | 4.26× |
| Read positions from an existing index | 96.88 | 431.71 | 4.46× |
| Read triangle indices | 36.96 | 172.40 | 4.66× |
| Expand a sparse morph | 35.38 | 410.45 | 11.60× |
| Assemble a GLB in a new vector | 556.24 | 570.30 | 1.03× |
| Assemble into a reused vector | 97.78 | 96.62 | 0.99× |
| Prepare and wrap an owned BIN | 871.20 | 1326.60 | 1.52× |

The rename uses `Editable` and a typed gltf-rs document. It excludes serialization. Geometry reads use
`GeometryReader`. Borrowed chunk assembly was close overall and gltf-rs won some trials.
Use `glb::Frame` for slices or a buffered sink. For an owned BIN, reserve the final GLB length
before filling it. `glb::wrap_bin` then frames the payload in place with zero additional allocations.

A separate 0.4 read-only comparison collected the same mesh names from this fixture in 2.76 µs with
`Metadata`, 8.25 µs with gltf-rs and 13.68 µs with ugltf 0.0.1-beta. The parsers build different
representations. See the [benchmark record](docs/BENCHMARKS.md) for other sizes and tradeoffs.

### Editing a segmented BIN

Five paired runs against Inlay 0.8 on the same machine used two borrowed pieces per model. The first
piece contained the position records. Both versions wrote identical files and accepted the same edit.
The table reports median times and the median of the five paired changes separately.

| 60,000 vertices | 0.8 (µs) | 0.9 (µs) | Time saved |
| --- | ---: | ---: | ---: |
| Compare packed source to edited file | 675.75 | 40.38 | 94.3% |
| Compare strided source to edited file | 1,955.87 | 392.43 | 79.9% |
| Edit packed positions into a vector | 1,558.15 | 1,010.00 | 36.5% |
| Edit strided positions into a vector | 2,615.00 | 1,558.15 | 40.3% |

Use [the history harness](docs/PERFORMANCE.md#compare-versions) to repeat the measurements.
For streaming and temporary heap limits, see [finished models](docs/FINISHED.md).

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
| Append a mesh with local accessor IDs | `Bin::append_mesh` |
| Finish, inspect and stream a builder result | `Bin::finish_glb`, `Glb::parsed`, `Glb::size`, `Glb::write_to` |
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
Pin a reviewed Git revision in your Cargo manifest. Registry publication is disabled.

```toml
[dependencies]
inlay = { git = "https://github.com/tonewright/inlay", rev = "<full commit SHA>" }
```

The default `editable` feature provides a sonic-rs JSON tree. Set `default-features = false` to leave
it out. Checked geometry edits and the existing serde_json `Parsed` API work in either configuration.

Keep one revision across direct and transitive consumers. Check with `cargo tree --locked -i inlay`.
See [ownership](docs/BOUNDARIES.md), [roadmap](https://github.com/tonewright/inlay/blob/main/ROADMAP.md), [contributing](https://github.com/tonewright/inlay/blob/main/CONTRIBUTING.md) and [provenance](docs/PROVENANCE.md).

[GPL-3.0-or-later](LICENSE). No game or author assets are included.
