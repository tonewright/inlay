# GLB editing contract

**Status — built · 2026-12-24.** Byte-oriented operations on little-endian hosts. Inlay checks the fields it uses. It does not validate the full glTF schema.

## Container and accessors

A complete version 2 GLB holds JSON and optionally one embedded BIN buffer. Input lengths and four-byte padding must
agree. Extra chunks, URI buffers and other asset versions are rejected. `Parsed::built` accepts trusted caller-built JSON
and aligned pieces. Each view must fit in one piece. `document_mut` hands responsibility for document consistency to the caller.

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
Use `views()` and `accessors()` when constructing the JSON tables, then validate the finished model.
Unknown extension payloads can remain in untouched files. Geometry changes reject declared extensions
and extension-bearing primitive or view layouts because private references may alias the edited bytes.

## Vertex identity

Pass the attribute name explicitly. IDs may be unsigned scalars or the first lane of a scalar or VEC4 float32 attribute.
Float IDs must be integers from 0 through 16,777,215. The number of IDs must match the position count.
Keep repetitions in order. The caller decides which repetitions represent a split vertex. Inlay never invents
IDs for a mesh or infers identity across reorderings.

## Editing and fidelity

Select a mesh by zero-based index. Concatenate its primitives in stored order. Positions must be dense, finite,
aligned float32 VEC3 values. The replacement count must match. Values stay in the local coordinate frame.
Every instance of the mesh sees the edit. The caller can require a single instance before editing.

Reject extension-bearing geometry, a reused position accessor, overlapping views, shared sparse or image storage
and conflicting attribute lanes. Disjoint fields in a strided record are supported. These checks cover core GLB
references. They assume a structurally valid document and cannot interpret private references in extras.

| Operation | Guarantee |
| --- | --- |
| Parse and write, or apply identical positions | Exact original file bytes |
| Change positions with unchanged extrema | Preserve original JSON and every unrelated binary byte |
| Change extrema | Recompute affected bounds and serialize the JSON document. Key order, whitespace and numeric spelling can change. |
| Append a position morph | Keep original binary prefix, existing accessor numbers, unrelated extras and target order. Serialize new bounds and default weight as JSON numbers widened from f32. |
| Compare an edit | Compare parsed JSON excluding selected bounds, and binary bytes outside the selected XYZ lanes. Call `positions` to validate finite values. |

Bounds are not a source digest. Verify the source separately. Position edits leave normals, tangents, morph deltas and skin weights unchanged.
[Explicit skin edits](SKIN.md) have a separate contract. The caller decides whether a geometry change requires further work.
