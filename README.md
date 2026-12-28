<h1 align="center">Inlay</h1>

<p align="center">Read, edit and write binary glTF 2.0 files in Rust.</p>

<p align="center">
  <a href="https://github.com/tonewright/inlay/actions/workflows/check.yml"><img src="https://github.com/tonewright/inlay/actions/workflows/check.yml/badge.svg?branch=main&amp;event=push" alt="Check Inlay"></a>
  <img src="https://img.shields.io/badge/Rust-1.95%2B-d9c08a?labelColor=161920" alt="Rust 1.95 or later">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-d9c08a?labelColor=161920" alt="GPL-3.0-or-later"></a>
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="docs/VALIDATION.md">Readers and edits</a> ·
  <a href="docs/FINISHED.md">Assembly</a> ·
  <a href="examples/workflows.rs">Examples</a> ·
  <a href="#performance">Performance</a>
</p>

Inlay edits vertex positions, skin weights and morph targets while preserving vertex order
and unrelated binary data. Read from a byte slice and write to a vector or any `std::io::Write` sink.

A GLB contains JSON and at most one embedded binary buffer (BIN). For standalone `.gltf` files,
external resources or image loading, see [gltf-rs](https://docs.rs/gltf/1.4.1/gltf/).

## Choose an API

| Task | Start with | Guide |
| --- | --- | --- |
| List meshes and nodes without reading the BIN | `Metadata::read` | [Readers](docs/VALIDATION.md#choose-a-reader) |
| Extract positions, indices or custom attributes | `GeometryReader::of` | [Geometry](docs/VALIDATION.md#read-geometry) |
| Check a file or edit geometry | `Parsed::validated` | [Validation](docs/VALIDATION.md#validation-scope) |
| Change JSON while borrowing the BIN | `Editable::of` | [File layout](docs/FORMAT.md) |
| Read attributes in corner order | `Accessor::gather_floats` | [Indexed reads](docs/STREAMS.md#gather-triangle-corners) |
| Edit joint weights | `check_skin_edit`, `mesh_influences_to_bytes` | [Skinning](docs/SKIN.md) |
| Read custom vertex IDs | `Parsed::vertex_ids` | [Vertex identity](docs/FORMAT.md#vertex-identity) |
| Append or reorder morphs | `append_sparse_morphs`, `remap_animated_morph_targets` | [Morph targets](docs/VALIDATION.md#add-a-position-morph) |
| Read sparse morphs or animation tracks | `checked_geometry`, `samplers` | [Streaming](docs/STREAMS.md) |
| Copy a mesh or reuse a finished GLB | `mesh_copy`, `Bin::finish_glb` | [Assembly](docs/FINISHED.md) |
| Estimate decoded size before import | `instance_counts` | [Budgets](docs/VALIDATION.md#handling-large-inputs) |
| Combine encoded JSON and binary data | `glb::Frame`, `glb::wrap_bin` | [Allocation costs](docs/PERFORMANCE.md) |

## Install

Use Rust 1.95 or later on a little-endian target. Add the Git dependency to `Cargo.toml`
and commit `Cargo.lock` to keep the resolved revision.

```toml
[dependencies]
inlay = { git = "https://github.com/tonewright/inlay", branch = "main", version = "0.11" }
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

From a checkout, run `cargo run --locked --example workflows` to try the
[in-memory examples](examples/workflows.rs). Run `cargo doc --locked --no-deps --open` for the API reference.

## Performance

Writing skin weights for 60,000 vertices across 400 primitives took **4.84 ms** with
`mesh_influences_to_bytes` and **194.58 ms** with one replacement per primitive.
Both paths produced identical files. On a packed mesh of the same size, appending one
position morph took **158 µs** in 0.11 and **316 µs** in 0.10, excluding parsing and output.

### Comparison with gltf-rs

Median microseconds for a 2.78 MB GLB with 60,000 vertices, a 32-byte stride and ten
sparse targets. Lower is faster.

| Operation | Inlay 0.11 | gltf-rs 1.4.1 |
| --- | ---: | ---: |
| Parse JSON and rename a mesh | 7.27 | 17.74 |
| Open and read positions | 107.05 | 468.87 |
| Read positions from an open model | 92.28 | 448.59 |
| Read indices from an open model | 18.00 | 155.80 |
| Expand a sparse morph | 32.28 | 406.30 |
| Assemble into a new vector | 658.99 | 646.32 |
| Assemble into a reused vector | 105.66 | 103.71 |
| Prepare an owned BIN and assemble | 1,175.79 | 1,738.31 |

Six paired runs with default features on one logical CPU of a Windows i9-13900KF, Rust 1.95,
with other builds active. The rename excludes serialization. Geometry reads use `GeometryReader`.
Inlay took less time in 2 of 6 fresh assembly runs and 1 of 6 reused-buffer runs.
With an owned BIN, `wrap_bin` reused the allocation and won 6 of 6 runs.

[Reproduce the comparison](docs/PERFORMANCE.md#compare-with-gltf-rs) · [Version comparisons](docs/BENCHMARKS.md)

## Project

[Scope](docs/BOUNDARIES.md) · [Changelog](CHANGELOG.md) · [Roadmap](https://github.com/tonewright/inlay/blob/main/ROADMAP.md) · [Contributing](https://github.com/tonewright/inlay/blob/main/CONTRIBUTING.md) · [Security](https://github.com/tonewright/inlay/blob/main/SECURITY.md) · [Source credits](docs/PROVENANCE.md) · [GPL-3.0-or-later](LICENSE)
