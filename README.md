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
| Read selected vertex rows | `gather_floats`, `gather_integers`, `gather_influences` | [Indexed reads](docs/STREAMS.md#gather-triangle-corners) |
| Stream indexed or implicit faces | `visit_triangles` | [Triangles](docs/STREAMS.md#visit-complete-faces) |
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
inlay = { git = "https://github.com/tonewright/inlay", tag = "v0.12.0" }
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

Inlay returns errors without logging. Use `{error}` for a single-line message and
[match the error variant](docs/VALIDATION.md#handle-errors) to decide how to recover.

For untrusted files, cap the input size and [set reader limits](docs/VALIDATION.md#handling-large-inputs)
before validation. A small sparse accessor can describe a large decoded array.

From a checkout, run `cargo run --locked --example workflows` to try the
[in-memory examples](examples/workflows.rs). Run `cargo doc --locked --no-deps --open` for the API reference.

## Performance

On a 60,000-vertex mesh with a 32-byte stride, Inlay 0.12 checked position changes
in **62.52 µs** and read triangle indices in **9.92 µs**. These operations took 67% and
24% less time than in 0.11 on the same Linux runner. See the [version comparison](docs/BENCHMARKS.md#version-012)
for results on other processors and [edits across 4,000 primitives](docs/BENCHMARKS.md#parsing-and-position-edits).

### Comparison with gltf-rs

Median microseconds for a 2.78 MB GLB with 60,000 vertices, a 32-byte stride and ten
sparse targets. Lower is faster.

| Operation | Inlay 0.12 | gltf-rs 1.4.1 |
| --- | ---: | ---: |
| Parse JSON and rename a mesh | 4.63 | 12.85 |
| Open and read positions | 72.92 | 480.99 |
| Read positions from an open model | 62.29 | 464.32 |
| Read indices from an open model | 9.57 | 180.17 |
| Expand a sparse morph | 11.95 | 443.91 |
| Assemble into a new vector | 58.17 | 58.23 |
| Assemble into a reused vector | 58.35 | 58.73 |
| Prepare an owned BIN and assemble | 103.25 | 121.10 |

These [Linux measurements](https://github.com/tonewright/inlay/actions/runs/52513862372)
use Rust 1.95 and a shared AMD EPYC 9V74 runner. Each row shows the medians of 15 alternating
batches per library. The rename excludes serialization. Geometry reads use `GeometryReader`.
Both libraries copy a borrowed BIN into the output and took about the same time here.
If you own the BIN, `wrap_bin` can reuse its allocation. Timings vary with hardware and allocator.

[Reproduce the comparison](docs/PERFORMANCE.md#compare-with-gltf-rs) · [Version comparisons](docs/BENCHMARKS.md)

## Project

[Scope](docs/BOUNDARIES.md) · [Compatibility](https://github.com/tonewright/inlay/blob/main/RELEASING.md#compatibility) · [Changelog](CHANGELOG.md) · [Roadmap](https://github.com/tonewright/inlay/blob/main/ROADMAP.md) · [Contributing](https://github.com/tonewright/inlay/blob/main/CONTRIBUTING.md) · [Security](https://github.com/tonewright/inlay/blob/main/SECURITY.md) · [Source credits](docs/PROVENANCE.md) · [GPL-3.0-or-later](LICENSE)
