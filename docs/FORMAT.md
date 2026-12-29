# GLB editing contract

**Inlay 0.11 · 2026-12-29.** Supported layouts and byte preservation on little-endian targets. See [validation](VALIDATION.md) for the subset of glTF that Inlay checks.

## Container and accessors

A complete version 2 GLB holds JSON and optionally one embedded BIN buffer. Input lengths and four-byte padding must
agree. For a JSON-only file, omit `buffers`. An empty array, URI buffers, extra chunks and other asset versions are rejected. `Parsed::built` accepts trusted caller-built JSON
and aligned pieces. Each view must fit in one piece.

For JSON-only changes, `Editable::of` parses a full sonic-rs tree and borrows the BIN. It rejects duplicate
`asset`, `asset.version`, `buffers` and embedded `byteLength` fields. Use unique keys throughout the document.
After `document_mut`, output checks the version and buffer declarations again. It can change whitespace and
field order while preserving untouched number tokens and all BIN bytes. Validate geometry separately.

`glb::Frame` checks padded lengths and the GLB size limit. The caller supplies valid JSON and matching BIN data.

Read scalar, VEC2 through VEC4 and MAT4 data. Integer normalization follows glTF. Sparse indices must be unsigned,
strictly increasing and within the accessor. Sparse logical counts may exceed the size of the BIN in bytes.
Bound input sizes in the caller. See [validation](VALIDATION.md) and [allocation limits](PERFORMANCE.md).
MAT2, MAT3, decompression and external resources are outside this version.

## Constructing a model

Use `Bin::floats` for packed attributes. For interleaved records fill a view, call `set_stride` in bytes
and attach each typed accessor at its own byte offset. A view's stride is fixed once attached. The builder
checks record sizes, finite float fills, alignment and index layouts. Encoded `raw` bytes remain opaque.
Use [`finish_glb`](FINISHED.md) to add storage tables to the root, then validate the finished model.
Unknown extension payloads can remain in untouched files. Checked position edits reject declared extensions
and extensions on the selected position accessor, primitive or buffer views because private references may alias the edited bytes.
For dense float positions, the view offset, accessor offset and stride must each be a multiple of four bytes.
Two offsets of two bytes each fail this check even though the first float starts at byte four.

## Vertex identity

Pass the attribute name to `model.vertex_ids(mesh, primitive, "_VERTEX_ID")`. The name is application-defined.
IDs may be unnormalized unsigned scalars or the first component of a scalar or VEC4 float32 attribute.
Float IDs must be integers from 0 through 16,777,215. The number of IDs must match the position count.
Repeated IDs stay in order. For example, `[7, 42, 7]` produces three entries. Your application decides
whether the two occurrences of `7` identify the same source vertex.

## Editing and fidelity

Select a mesh by zero-based index. Concatenate its primitives in stored order. Positions must be dense, finite,
aligned float32 VEC3 values. The replacement count must match. Values stay in the local coordinate frame.
Every instance of the mesh sees the edit. The caller can require a single instance before editing.

Position writers reject extension-bearing geometry, reused position accessors, overlapping views,
shared sparse or image storage and conflicting attribute lanes. Disjoint fields in a strided record are supported. These checks cover core GLB
references. They assume a structurally valid document and cannot interpret private references in extras.

The table assumes a freshly parsed file with no other edits. Identical positions require identical
float bits, including the sign of zero. Calling `document_mut` or constructing a new model with
`Parsed::built` removes the guarantee of preserving the original JSON encoding.

| Operation | Guarantee |
| --- | --- |
| Parse and write, or apply identical positions | Exact original file bytes |
| Change positions with unchanged extrema | Preserve original JSON and every unrelated binary byte |
| Change extrema | Recompute affected bounds and serialize the JSON document. Key order, whitespace and numeric spelling can change. |
| Append a position morph | Keep original binary prefix, existing accessor numbers, unrelated extras and target order. Serialize new bounds and default weight as JSON numbers widened from f32. |
| Remap named targets | Update slots across all primitives and weight overrides. Retain the entire BIN, even for discarded slots. |
| Remap animated targets | Append selected weight streams as float32 and keep the original BIN prefix. Unaffected channels keep their original samplers. |
| Edit skin sets | Preserve unrelated lanes, including interleaved data. Widening appends new joint streams and redirects affected attributes. |
| Copy a mesh | Borrow each referenced view once and renumber core references. Unreferenced data and original offsets are not retained. |
| Compare an edit | Compare parsed JSON excluding selected bounds, and binary bytes outside the selected XYZ lanes. Call `positions` to validate finite values. |

Position edits leave normals, tangents, morph deltas and skin weights unchanged.
Recompute derived data if the new geometry requires it. See [skin edits](SKIN.md) for weight and palette changes.
