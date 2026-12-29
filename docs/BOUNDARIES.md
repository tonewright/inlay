# What Inlay checks

**Inlay 0.12 · 2026-12-29.** Inlay handles GLB bytes, storage and core geometry. Your application selects the data to change and decides what the result means.

| Task | Inlay | Your application |
| --- | --- | --- |
| Open a file | Checks GLB headers, lengths and embedded buffer declarations | Reads bytes, caps file size and sets [decode limits](VALIDATION.md#handling-large-inputs) |
| Select geometry | Lists meshes, nodes, primitives and instances in document order | Resolves duplicate names and decides whether to edit every instance |
| Edit positions | Checks storage isolation, preserves vertex order and updates changed bounds | Supplies local coordinates and decides whether to recalculate normals or tangents |
| Read custom attributes | Decodes a named stream and preserves repeated IDs | Defines the semantic and maps IDs across topology changes |
| Edit a skin | Checks palette slots, storage widths and individual weights | Chooses joints, influence counts, normalization and sum tolerances |
| Read animations | Resolves selected tracks, keys and cubic tangents | Evaluates interpolation and applies transforms |
| Remap morphs | Keeps primitive targets, names and instance weights aligned. Can rewrite weight channels | Selects the order, names and animation policy |
| Copy a mesh | Checks references and borrows shared views | Remaps scene links, materials and application metadata |
| Estimate decoded size | Counts vertices, corners, attributes and targets per instance | Sets row costs, caps work and chooses a memory limit |
| Write output | Emits headers, JSON, BIN data and padding | Flushes the writer, handles partial writes and replaces files |

## Where to check counts

Use [`instance_counts`](VALIDATION.md#handling-large-inputs) for scene-wide estimates.
It counts each referencing node, including nodes outside the active scene. For a single
mesh, sum the resolved primitives’ `count` and `corners` with checked arithmetic.
Use the result to bound the arrays your application will allocate.

When inspecting a skin, `checked_geometry()?.skins()?` reports the stored matrix count.
`inverse_bind_matrices` returns the joint prefix, or `None` for implicit identities.
Comparing the decoded length with the number of joints cannot detect extra stored rows.

## Before editing

A mesh can pass geometry validation and still share its position accessor with another mesh.
Changing that accessor would change both meshes. Call `check_position_edit(mesh)` to detect this
before computing replacement positions. The position writers repeat the check.

A single mesh can also appear on multiple nodes. Those nodes share the mesh by design.
Use `instances(mesh)` to check how many nodes reference it. If you need a per-node change,
consider editing the node transform instead.

See [validation scope](VALIDATION.md#validation-scope) for the checks each reader performs
and [editing guarantees](FORMAT.md#editing-and-fidelity) for the bytes each operation preserves.

## Code organization

Use `src/lib.rs` to find public exports. The internal directories group code by operation.

| Location under `src/` | Responsibility |
| --- | --- |
| `error.rs` | `ReadError`, JSON context and single-line display. The application owns logging. |
| `glb.rs`, `chunk.rs` | Frame lengths and padding, contiguous and segmented BIN views. |
| `model/` | Document fields, component types, animation layouts, byte ranges and resource limits. |
| `accessor/` | Resolve a stream, decode contiguous ranges and gather selected rows. |
| `bin/` | Build and align streams, append animation data and rebase references. `Payload` owns the segments. |
| `parsed.rs`, `finish.rs`, `editable.rs` | Parsed documents, immutable output with cached JSON and optional JSON editing. |
| `read/`, `triangles.rs` | Geometry, scene and animation reads. `GeometryReader` and `Parsed` share decoding in `read/geometry.rs`. |
| `validate/` | Storage, geometry, hierarchy and reference checks. `CheckedGeometry` retains resolved accessors. |
| `edit/` | Position, skin, row and morph edits, mesh copying and shared storage checks. `lane.rs` checks overlaps. |

The public entry points are [listed by task](../README.md). Edit plans and storage indexes are private to the operation.

## What ships

The Cargo package contains the library, tests, examples, native benchmarks, documentation,
license and Cargo metadata. The comparison and fuzz workspaces are separate.
Building the library requires neither gltf-rs nor a graphics application.
