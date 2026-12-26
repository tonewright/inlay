# Inlay

[![Check Inlay](https://github.com/tonewright/inlay/actions/workflows/check.yml/badge.svg?branch=main&event=push)](https://github.com/tonewright/inlay/actions/workflows/check.yml)
[![License GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)

Read, build and edit binary glTF 2.0 files (GLB) in Rust. Change vertex positions or skin weights
without reordering vertices or overwriting unrelated attributes. Read from a byte slice and write
to a vector or any `std::io::Write` destination.

Inlay supports GLB with JSON and at most one embedded binary buffer (BIN). For standalone
`.gltf` files, external resources or image loading, see [gltf-rs](https://docs.rs/gltf/1.4.1/gltf/).

## Install

Inlay 0.9 requires Rust 1.95 and a little-endian target. Add this Git dependency to
`Cargo.toml`. Cargo needs read access to the repository. Inlay is distributed through Git only.

```toml
[dependencies]
inlay = { git = "https://github.com/tonewright/inlay", rev = "4090d391d7e837b82ec41ef9da502a5b1b15fbbe" }
```

Set `default-features = false` to omit `Editable` and its sonic-rs dependency.
Geometry reads, checked edits and GLB assembly work in either configuration.

## Move a mesh along its local Y axis

```rust
use inlay::{Parsed, ReadError};

fn lift(source: &[u8], mesh: usize) -> Result<Vec<u8>, ReadError> {
    let model = Parsed::validated(source)?;
    let mut points = model.positions(mesh)?;
    for xyz in &mut points {
        xyz[1] += 0.1;
    }
    model.positions_to_bytes(mesh, &points)
}
```

Mesh indices start at zero. The edit moves every instance of the mesh by 0.1 local units.
It requires dense float32 positions and rejects shared position storage. If the extrema change,
Inlay updates the bounds and serializes the JSON again. Other binary fields stay byte for byte
identical. See [what an edit preserves](docs/FORMAT.md#editing-and-fidelity).

For untrusted files, cap the input size and [set reader limits](docs/VALIDATION.md#handling-large-inputs)
before validation. A small sparse accessor can describe a large decoded array.

## Choose an API

| Task | Start with | Guide |
| --- | --- | --- |
| List meshes and nodes without reading the BIN | `Metadata::read` | [Readers](docs/VALIDATION.md#choose-a-reader) |
| Extract positions, indices or custom attributes | `GeometryReader::of` | [Geometry](docs/VALIDATION.md#read-geometry) |
| Check a file or edit geometry | `Parsed::validated` | [Validation](docs/VALIDATION.md#validation-scope) |
| Change JSON while borrowing the BIN | `Editable::of` | [File layout](docs/FORMAT.md) |
| Inspect triangles or edit joint weights | `Parsed::triangles`, `replace_influences` | [Skinning](docs/SKIN.md) |
| Read custom vertex IDs | `Parsed::vertex_ids` | [Vertex identity](docs/FORMAT.md#vertex-identity) |
| Add a position morph | `append_position_morph` | [Morph targets](docs/VALIDATION.md#add-a-position-morph) |
| Read sparse morphs or animation tracks | `checked_geometry`, `samplers` | [Streaming](docs/STREAMS.md) |
| Build a GLB and write it repeatedly | `Bin::append_mesh`, `Bin::finish_glb` | [Assembly](docs/FINISHED.md) |
| Combine encoded JSON and binary data | `glb::Frame`, `glb::wrap_bin` | [Allocation costs](docs/PERFORMANCE.md) |

From a checkout, run `cargo run --locked --example workflows` to try the
[in-memory examples](examples/workflows.rs). Run `cargo doc --locked --no-deps --open` for the API reference.

## Benchmarks against gltf-rs

Median time in microseconds on a 2.78 MB GLB with 60,000 vertices, a 32-byte stride and ten sparse targets.
Lower is faster.

| Operation | Inlay 0.9 | gltf-rs 1.4.1 |
| --- | ---: | ---: |
| Parse JSON and rename a mesh | 3.80 | 8.65 |
| Open and read positions | 77.63 | 358.78 |
| Read positions from an open model | 71.85 | 344.70 |
| Read indices from an open model | 12.20 | 92.41 |
| Expand a sparse morph | 27.34 | 308.87 |
| Assemble into a new vector | 447.22 | 446.92 |
| Assemble into a reused vector | 82.42 | 80.59 |
| Prepare an owned BIN and assemble | 693.86 | 1,135.50 |

Five runs on one logical CPU of a Windows i9-13900KF, Rust 1.95, default Inlay features,
revision `22f3425`. The rename excludes serialization. Geometry reads use `GeometryReader`.
Assembly from borrowed chunks was close. With an owned BIN, `wrap_bin` reuses its allocation.

[Reproduce the comparison](docs/PERFORMANCE.md#compare-with-gltf-rs) · [Version comparisons](docs/BENCHMARKS.md)

## Project

[Scope](docs/BOUNDARIES.md) · [Changelog](CHANGELOG.md) · [Contributing](https://github.com/tonewright/inlay/blob/main/CONTRIBUTING.md) · [Security](https://github.com/tonewright/inlay/blob/main/SECURITY.md) · [Source credits](docs/PROVENANCE.md) · [GPL-3.0-or-later](LICENSE)
