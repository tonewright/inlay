# Validating and editing a GLB

**Status — built · 2026-12-24.** Use this guide to choose a reader, check geometry once and preserve the bytes outside your edit. See the [format contract](FORMAT.md) for accepted layouts.

## Choose a reader

| Goal | API | Work performed |
| --- | --- | --- |
| List meshes and nodes | `Metadata::read(reader, json_limit)` | Reads 20 header bytes and exactly the padded JSON block. Skips unrelated JSON fields and leaves the BIN header unread. The limit is in bytes. |
| Inspect a complete byte slice | `Metadata::of` | Checks the header and total length. Returns owned names, node references and primitive counts. |
| Extract mesh data | `GeometryReader::of` | Reads the mesh, view and accessor tables, skips unrelated data and borrows the BIN. Checks requested spans during access. |
| Edit only JSON with the default `editable` feature | `Editable::of` | Checks framing, version and embedded buffer length. Rechecks declarations on changed output. Use `Parsed::validated` on the result for geometry checks. |
| Retain unknown JSON and original bytes | `Parsed::of` | Checks framing, version and embedded buffer length. Borrows the file and builds an editable JSON tree. |
| Pass storage to a separate schema reader | `Parsed::of` then `validate_storage` | Also checks all views, accessors, sparse IDs and payloads, finite stored floats and primitive attribute references. |
| Consume supported geometry | `Parsed::validated` | Runs storage checks and checks mesh, scene, skin and animation references described below. Returns the same borrowed `Parsed`. |
| Check a modified document | `Parsed::validate` | Repeats geometry checks on the current document and binary pieces. |

1. Limit file sizes before loading a file. Choose one entry point above. The metadata projection skips most fields and cannot certify a complete file.
2. Use `mesh_names` and `nodes` to distinguish meshes from instances. `mesh_index` requires a unique name. `instances` yields all nodes referencing a mesh. Choose your own policy for duplicate names, instances and transforms.
3. Read `primitives` in document order. `triangle_indices` returns stored winding order. `attribute_f32::<3>` reads normals or local XYZ, and `attribute_f32::<2>` reads UVs. Coordinates, repeated vertices and float32 signs stay intact.
4. Read `skin_joints` in palette order. `inverse_bind_matrices` returns column-major matrices or `None` for implicit identities. `influence_set` returns four u16 joint indices and four f32 weights per vertex. Integer weights are scaled. Apply your own limit on sets and tolerance on sums.
5. Call `check_position_edit` before starting expensive authoring work. The write methods also check storage isolation, vertex count and finite values before output. Apply the result to all instances or refuse the edit according to your policy.

## Choose the read-only geometry index

Use `GeometryReader` when you need geometry and can skip the rest of the scene. The reader keeps mesh names,
primitive attribute mappings, index references and position targets. Custom semantic names are preserved. Call
`attribute` once and reuse the accessor for successive `floats` windows. The index borrows binary data from your
original slice. Dropping it leaves that slice untouched.

```rust
use inlay::{GeometryReader, ReadError};

fn load(bytes: &[u8]) -> Result<Vec<[f32; 3]>, ReadError> {
    GeometryReader::of(bytes)?.positions(0)
}
```

This projection skips node transforms, skin tables, materials, extensions and extras. Like `Parsed::of`, it checks
storage as you access it. Use `Parsed::validated` to check every accessor and core scene reference before editing.
Both paths use the same binary layout, sparse checks and numeric decoding. Reopen the original bytes with
`Parsed` for edits. Version 0.3 keeps the 0.2 position APIs and adds the index.

## Validation scope

Geometry checks cover primitive modes and element counts, attribute formats and lengths, index type and range,
matching morph counts, palette references, inverse binds, parent cycles, multiple parents, scene roots, finite local
transforms, mesh and node weights, and animation sampler, accessor and node links. Geometry with missing
POSITION bounds fails. Supplied bounds must have ordered finite components of the right width. Their numeric
extrema are not compared to every source vertex. Compute `inlay::bounds` for each primitive when needed.

Validation does not certify materials, camera and texture graphs, animation semantics, extension behavior, quaternion
normalization, geometric quality or application policy. Keep a schema validator where those matter. A validated file
can still be unsuitable for editing. A file with shared position storage is one example.

| Error | Caller action |
| --- | --- |
| `Invalid { path, reason }` | Display the affected field or index and the failed constraint. |
| `Malformed` | Inspect framing and required fields. |
| `Unsupported` | Choose another representation or keep the source read-only. |
| `Limit` | Use a smaller range or an explicit output budget where available. |
| `ValidationLimit` | Inspect the aggregate geometry workload before raising the validation ceiling. |
| `Io` | Report the failed read or write and discard partial output. |

## Add a position morph

1. Select one single-primitive mesh with float32 XYZ positions. Existing targets must have matching names. Keep animation tracks, node weight overrides and extended geometry out of this operation.
2. Supply one finite local XYZ displacement per vertex, a fresh name and a finite signed default weight to `append_position_morph`. For compatible input, all-zero data returns zero without changing the model.
3. Check the returned nonzero count. Existing targets retain their order. Missing previous defaults become zeros. The new bounds include implicit zeros where applicable. Existing BIN bytes remain a borrowed prefix on a parsed file.
4. Call `validate` and `write_to`. Publish only after all writes and the final flush succeed. For multiple edits, stage a separate document and discard it if a later operation fails.

Use `target_names` and `morph_positions` to read the result. For sparse data without a base, `Accessor::moved`
visits stored entries, which may themselves be zero. For mixed or dense data use `floats` with a reusable slice.
The [runnable example](../examples/triangle.rs) builds a skinned model and writes all three stages.

## Handling large inputs

Set `Limits` when calling `Parsed::of_with_limits`, `GeometryReader::of_with_limits`,
`Metadata::of_with_limits` or `Editable::of_with_limits`. The default JSON and aggregate validation
limits are unrestricted. Choose explicit ceilings for files from untrusted sources.

| Limit | When it applies |
| --- | --- |
| `json_bytes` | All readers check the padded chunk size before parsing. `Metadata::read` accepts this limit directly. |
| `decoded_bytes` | Per numeric result, default 256 MiB. Includes dense arrays, returned indices, joint and weight sets, inverse binds, weight arrays and sparse collection capacity. Caller-provided range slices remain usable. |
| `validation_elements` | `Parsed::validate_storage` counts every logical accessor row, including implicit sparse zeros. `validate` also counts index rows and paired skin rows per primitive reference. Both check again after mutable access. |

The file, JSON tree, tables, edit buffers, caller allocations and output GLB can coexist. These limits
do not bound total memory. Limit file size and CPU time separately. Block validation also keeps the
existing safety ceiling of 256 MiB of equivalent dense work per index or skin stream.

## Upgrading from 0.4

The five checked position operations, `Parsed::of`, `Parsed::validated`, `json_chunk` and morph
append keep their signatures. The builder and error changes require source updates.

| Before | In 0.5 |
| --- | --- |
| `bin.floats("VEC3", 3, n, fill)` | `bin.floats(Dimensions::Vec3, n, fill)?` |
| `bin.accessor(view, FLOAT, "VEC3", n)` | `bin.accessor(view, Component::F32, Dimensions::Vec3, n, byte_offset)?` |
| Mutate `bin.views` and `bin.accessors` | Call `set_stride` before attaching accessors. Inspect records through `views()` and `accessors()`. |
| Infallible builder calls | Propagate `Result` from `with_capacity`, `view_f32`, `view_u32`, `view_u16`, `raw`, `append` and `bin::rebase`. |
| `ReadError::Io(String)` | Inspect `std::io::Error`. Use a wildcard arm for the non-exhaustive enum. `Clone`, `PartialEq` and unwind safety traits are no longer guaranteed. |

`values_with_limit` now observes the tighter of the reader and call budgets. Raise `decoded_bytes` at
construction to decode a larger result. `moved` returns `None` if collecting all stored results would
exceed the budget. Use `try_moved` to distinguish that error from mixed or dense storage.
See the [triangle builder](../examples/triangle.rs) and [workflows](../examples/workflows.rs).

## Upgrading from 0.1

The five position methods keep their signatures. `Accessor::values`, `Bin::indices`, `Bin::influences`,
`Bin::bound`, `Bin::morph`, `bin::number` and `bin::numbers` now return `Result`. `Bin::inverse_binds`
takes a slice of matrices and returns `Result`. Match the new error variants. Use `Parsed::view`,
`Parsed::accessor` and `Parsed::bin` in place of low-level span and storage internals. Raw payloads and custom semantics remain caller-owned. Validate the assembled model before publishing it.

## Import and row editing in 0.7

1. Use `Parsed::of_with_limits` with input and work limits suitable for the application.
2. Call `validate_document` for storage and supported core references before selective reads. For all
   geometry call `validate` followed by `validate_references`. These checks include position bounds,
   scene and skin references, selected image, camera and material fields, and animation channels.
   Required extensions are refused. URI resolution, extension contents, duplicate JSON field detection
   and complete schema validation remain outside this check. JSON object keys follow serde_json semantics.
3. Use `animation_channels` to resolve node paths and sampler accessors. Times are finite, nonnegative
   and strictly increasing. Cubic output stores three entries per key per lane. Normalized integer
   rotation and weight tracks are accepted. The caller evaluates interpolation.
4. Use `visit_positions`, `visit_indices` or `visit_influences` to consume blocks in order. Discard
   partial results after any error. Each call checks its logical count against `validation_elements`.
   Use `check_triangles` when only the triangle count is needed. It requires explicit indices.
5. Call `edit_rows` with the original document and BIN. Propagate each error. Transform VEC3, VEC4
   and MAT4 float32 storage once per accessor. The same geometry semantic can be shared. Conflicting
   roles, ambiguous aliases and extended geometry are refused. Dense bases and sparse overrides both
   change. Implicit zeros must remain zero. `reverse_triangles` requires packed unsigned indices.
6. Recompute affected JSON bounds and frame the returned BIN. Keep the source until all checks pass.

For morphs use `append_sparse_morph` with unique ascending IDs and finite nonzero displacements.
`MorphIndices::Compact` selects u8, u16 or u32 from the largest ID. Existing targets are untouched.
Omitted deltas contribute positive zero to bounds. Use `append_position_rows` for signed zeros.
