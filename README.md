# Inlay

**Status — built · 2026-12-24.** A private Rust library for reading, building and editing glTF 2.0 binary files (GLB). The API is experimental.

Inlay changes vertex positions while preserving vertex order, custom data, skin weights and morph deltas.
It accepts byte slices and can write directly to a buffered sink. The caller chooses the mesh and owns file access.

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

Run `cargo bench --locked --bench geometry` for checked comparisons with gltf-rs 1.4.1.
Run `cargo bench --locked --bench allocations` separately for allocation counts, total allocated bytes and peak
live heap. See [measurements and limitations](docs/PERFORMANCE.md).

## Build and integrate

Use the pinned Rust toolchain on little-endian Windows or Linux. Run `cargo test --locked` from a clean checkout.
A consumer with read access to this repository can pin a reviewed revision in its Cargo manifest.

```toml
[dependencies]
inlay = { git = "https://github.com/tonewright/inlay", rev = "<full commit SHA>" }
```

Keep one revision across direct and transitive consumers. Check with `cargo tree --locked -i inlay`.
See [ownership](docs/BOUNDARIES.md), [roadmap](ROADMAP.md), [contributing](CONTRIBUTING.md) and [provenance](docs/PROVENANCE.md).

[GPL-3.0-or-later](LICENSE). No game or author assets are included.
