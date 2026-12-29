# Validating and editing a GLB

**Inlay 0.12 · 2026-12-29.** Choose how much of a file to parse, which references to check and how much decoded data to allow.

## Choose a reader

| Goal | API | Work performed |
| --- | --- | --- |
| List meshes and nodes | `Metadata::read(reader, json_limit)` | Reads 20 header bytes and exactly the padded JSON block. Skips unrelated JSON fields and leaves the BIN header unread. The limit is in bytes. |
| Inspect a complete byte slice | `Metadata::of` | Checks the header and total length. Returns owned names, node references and primitive counts. |
| Extract mesh data | `GeometryReader::of` | Reads the mesh, view and accessor tables, skips unrelated data and borrows the BIN. Checks requested spans during access. |
| Edit only JSON with the default `editable` feature | `Editable::of` | Checks framing, version and embedded buffer length. Rechecks declarations on changed output. Use `Parsed::validated` on the result for geometry checks. |
| Retain unknown JSON and original bytes | `Parsed::of` | Checks framing, version and embedded buffer length. Borrows the file and builds an editable JSON tree. |
| Check core geometry | `Parsed::validated` | Calls `Parsed::of` and then `validate`. |

For untrusted input, [set limits](#handling-large-inputs) before constructing a reader.
Use `read_json` on a stream or `prefix_json` on a slice to read other fields from the JSON chunk.
Both cap the padded JSON length but skip the asset version and binary data.

## Read geometry

Use `GeometryReader` when you need geometry and can skip the rest of the scene. The reader keeps mesh names,
primitive attribute mappings, index references and position targets. Custom semantic names are preserved. Call
`attribute` once and reuse the accessor for successive `floats` windows. The index borrows binary data from the original slice.

```rust
use inlay::{GeometryReader, ReadError};

fn load(bytes: &[u8]) -> Result<Vec<[f32; 3]>, ReadError> {
    GeometryReader::of(bytes)?.positions(0)
}
```

`GeometryReader` skips transforms, skin tables, materials, extensions and extras.
Use `Parsed` to edit the document or inspect its scene graph.

1. Choose a mesh index. `mesh_index` requires a unique name. `instances(mesh)` lists all nodes using the mesh.
2. Read primitives in document order. `triangle_indices` returns the stored winding order. Use `attribute_f32::<3>` for normals and `attribute_f32::<2>` for UV coordinates.
3. Before editing, call `check_position_edit` to detect shared or unsupported storage. Writers check again before output. See [position edits](FORMAT.md#editing-and-fidelity).

## Validation scope

Call these methods on a `Parsed` model. Repeat the relevant checks after mutable access.

| Method | Checks |
| --- | --- |
| `validate_storage()` | Views and accessors, including unused storage, sparse IDs and payloads, finite stored floats and primitive attribute references. |
| `validate()` | Storage plus primitive modes, counts, formats, index ranges, morph counts, joint palettes, inverse binds, scene hierarchy, transforms, weights and animation links. |
| `checked_geometry()` | The same checks as `validate()`. Retains the [geometry index](STREAMS.md#inspect-geometry-repeatedly) for reuse. |
| `validate_references()` | Additional fields and references, including images, cameras, materials and animation channels. Rejects required extensions. Run after storage or geometry checks. |
| `validate_document()` | `validate_storage()` followed by `validate_references()`. Useful before selective geometry reads. |

For the broadest checks, call `validate()` and then `validate_references()`. Inlay does not resolve
URIs, interpret extension payloads or validate the complete glTF schema. Check geometric quality
and quaternion normalization separately.

Geometry validation requires finite, ordered `POSITION` bounds of the right width.
Use `inlay::bounds` on each primitive to verify exact extrema. Validation can also succeed for
[shared positions](BOUNDARIES.md#before-editing) that the edit methods reject.

## Handle errors

Format `{error}` for display. It escapes control characters and keeps the original pointer intact. Match variants for control flow.

| Error | Caller action |
| --- | --- |
| `Invalid { path, reason }` | Use the pointer and constraint. Sampler paths start at the selected animation in `Samplers`. Accessor paths and errors from `Parsed` animation methods start at the document root. |
| `Malformed` | Inspect framing and required fields. |
| `Unsupported` | Choose another representation or keep the source read-only. |
| `Limit` | Use a smaller range or an explicit output budget where available. |
| `ValidationLimit` | Inspect the aggregate geometry workload before raising the validation ceiling. |
| `Io` | Report the failed read or write and discard partial output. |

## Add a position morph

1. Select a single-primitive mesh with float32 XYZ positions. Existing targets must have matching names. Keep animation tracks, node weight overrides and extended geometry out of this operation.
2. Supply one finite local XYZ displacement per vertex, a fresh name and a finite signed default weight to `append_position_morph`. For compatible input, all-zero data returns zero without changing the model.
3. Check the returned nonzero count. Existing targets retain their order. Missing previous defaults become zeros. The new bounds include implicit zeros where applicable. Existing BIN bytes remain a borrowed prefix on a parsed file.
4. Call `validate` and `write_to`. Publish only after all writes and the final flush succeed. For multiple edits, discard the working document if a later operation fails.

Use `target_names` and `morph_positions` to read the result. For sparse data without a base, `Accessor::moved`
visits stored entries, which may themselves be zero. For mixed or dense data use `floats` with a reusable slice.
The [runnable example](../examples/triangle.rs) builds a skinned model and writes all three stages.

## Append several targets

Use `append_position_batch` with an exact-size row iterator per name, or `append_sparse_morphs`
with strictly increasing `(vertex, delta)` pairs. A sparse delta must be finite and nonzero.
Names must be nonempty and unique. Both calls return moved counts in input order. A zero count
adds no slot. The whole batch succeeds or the model stays unchanged.

## Remap named targets

Provide the original slot numbers in output order. This example keeps the second target,
renames it and removes the other slots from mesh 0.

```rust
fn select(file: &mut inlay::Parsed<'_>) -> Result<(), inlay::ReadError> {
    file.remap_morph_targets(&[inlay::MorphRemap { mesh: 0, keep: &[(1, "Lift")] }])
}
```

A mesh can appear once per call. An empty selection removes `extras.targetNames`, primitive
`targets`, mesh defaults and all node overrides. Other selections update those fields. Unreferenced accessors and BIN data stay in place. The call checks slot alignment
across the entire selection before mutation. It does not validate accessor data.

A pure rename preserves weight animation. Reordering or removing slots fails on affected
weight animation or unsupported extensions.

Use `remap_animated_morph_targets` with the same selection to include weight tracks. It validates
all core channels in each affected animation. It remaps LINEAR and STEP values and all three
CUBICSPLINE rows per key. A shared sampler splits only when its users need different outputs.
Removing every slot also removes the affected channels. The edit fails if this would leave an
empty animation. Remove that clip explicitly if you intend to discard it. See [fidelity](FORMAT.md#editing-and-fidelity).

## Handling large inputs

Use `instance_counts` to apply your decoded byte budget once per primitive per node, including
repeated mesh instances. Multiply the counts by your row sizes with checked arithmetic and
return an error from the callback as soon as the budget runs out. The walk reads only metadata.
An explicitly empty legacy index stream contributes zero corners. Validate geometry separately.


```rust
use inlay::{Limits, Parsed, ReadError};

fn inspect(bytes: &[u8]) -> Result<(), ReadError> {
    let limits = Limits {
        json_bytes: 8 << 20,
        decoded_bytes: 64 << 20,
        validation_elements: 20_000_000,
    };
    let model = Parsed::of_with_limits(bytes, limits)?;
    model.validate()?;
    model.validate_references()
}
```

These example limits allow 8 MiB of JSON and 64 MiB per decoded array.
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

## Edit rows in a batch

`accessor_uses` reports each core reference with its attribute semantic, index mode, bind
or animation role. Use it to decide which transformations apply. Resolve animation paths
through the channel API before transforming sampler output.


1. Set input and work limits with `Parsed::of_with_limits`.
2. Run the [validation checks](#validation-scope) required for your data.
3. Use `animation_channels` to resolve node paths and sampler accessors. Times are finite, nonnegative
   and strictly increasing. Cubic output stores three entries per key per lane. Normalized integer
   rotation and weight tracks are accepted. The caller evaluates interpolation.
4. Use `visit_positions`, `visit_indices` or `visit_influences` to consume blocks in order. Discard
   partial results after any error. Each call checks its logical count against `validation_elements`.
   Use `check_triangles` when only the triangle count is needed. It requires explicit indices.
   For implicit triangles, `Primitive::visit_triangles` also applies the limit to the corner count.
5. Call `edit_rows` with the original document and BIN. Propagate each error. Transform VEC3, VEC4
   and MAT4 float32 storage once per accessor. The same geometry semantic can be shared. Conflicting
   roles, ambiguous aliases and extended geometry are refused. Dense bases and sparse overrides both
   change. Implicit zeros must remain zero. `reverse_triangles` requires packed unsigned indices.
6. Recompute affected JSON bounds and frame the returned BIN. Keep the source until all checks pass.

For morphs use `append_sparse_morph` with unique ascending IDs and finite nonzero displacements.
`MorphIndices::Compact` selects u8, u16 or u32 from the largest ID. Existing targets are untouched.
Omitted deltas contribute positive zero to bounds. Use `append_position_rows` for signed zeros.

## Upgrading from 0.4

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
