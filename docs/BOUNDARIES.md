# What Inlay checks

**Inlay 0.10 · 2026-12-28.** Inlay handles GLB bytes, storage and core geometry. Your application selects the data to change and decides what the result means.

| Task | Inlay | Your application |
| --- | --- | --- |
| Open a file | Checks GLB headers, lengths and embedded buffer declarations | Reads bytes, caps file size and sets [decode limits](VALIDATION.md#handling-large-inputs) |
| Select geometry | Lists meshes, nodes, primitives and instances in document order | Resolves duplicate names and decides whether to edit every instance |
| Edit positions | Checks storage isolation, preserves vertex order and updates changed bounds | Supplies local coordinates and decides whether to recalculate normals or tangents |
| Read custom attributes | Decodes a named stream and preserves repeated IDs | Defines the semantic and maps IDs across topology changes |
| Edit a skin | Checks palette slots, storage widths and individual weights | Chooses joints, influence counts, normalization and sum tolerances |
| Read animations | Resolves selected tracks, keys and cubic tangents | Evaluates interpolation and applies transforms |
| Remap morphs | Keeps primitive targets, names and instance weights aligned | Selects the order and names, handles animated weights |
| Copy a mesh | Checks references and borrows shared views | Remaps scene links, materials and application metadata |
| Estimate decoded size | Counts vertices, corners, attributes and targets per instance | Sets row costs, caps work and chooses a memory limit |
| Write output | Emits headers, JSON, BIN data and padding | Flushes the writer, handles partial writes and replaces files |

## Before editing

A mesh can pass geometry validation and still share its position accessor with another mesh.
Changing that accessor would change both meshes. Call `check_position_edit(mesh)` to detect this
before computing replacement positions. The position writers repeat the check.

A single mesh can also appear on multiple nodes. Those nodes share the mesh by design.
Use `instances(mesh)` to check how many nodes reference it. If you need a per-node change,
consider editing the node transform instead.

See [validation scope](VALIDATION.md#validation-scope) for the checks each reader performs
and [editing guarantees](FORMAT.md#editing-and-fidelity) for the bytes each operation preserves.

## What ships

The Cargo package contains the library, tests, examples, native benchmarks, documentation,
license and Cargo metadata. The comparison and fuzz workspaces are separate.
Building the library requires neither gltf-rs nor a graphics application.
