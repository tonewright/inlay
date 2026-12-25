# Editing skin weights and inspecting triangles

**Status — built · 2026-12-24.** Inlay 0.7 operates on mesh, primitive, skin and node indices. You choose the instances, bones, influence order and normalization policy.

## Read the source

1. Call `Parsed::validated` to check supported geometry, or `Parsed::of_with_limits` and then `validate` to set budgets.
2. Select a mesh with `instances` and inspect the node's skin. Every instance of a mesh sees changes to its attributes.
3. Use `triangles(mesh)` to read primitive descriptors. `attributes(None)` enumerates base semantics and accessor indices. `attributes(Some(target))` enumerates a morph target. Use `custom` for names beginning with an underscore.
4. Call `attribute` for a single optional stream or `sets("TEXCOORD_", limit)` for consecutive numbered streams. Check application-specific meanings yourself.
5. Call `corner_vertices` to expand indexed or implicit triangle corners. The stricter `triangle_indices` still requires explicit indices.
6. Read `skin_joints(skin)` for the palette. JOINTS values are slots in this array. Each slot contains an index into the document's nodes.
7. Call `influence_set(mesh, primitive, set, palette.len())` once per pair. Each set contains four lanes per vertex, including zero weights.

For header-only reads, pass an explicit byte cap to `read_json` on a reader or `prefix_json` on a slice.
You can deserialize a full serde_json Value or select fields with Serde. `json_prefix_len` checks the first
20 bytes and returns the total prefix size. These operations do not inspect the BIN, resolve references or
check the asset version. Use `Metadata::read` for the existing version-checked name projection.

## Write the edit

1. Resolve new nodes and their column-major inverse bind matrices. Pass them together to `append_joints` in palette order. Existing joint slots remain stable. If all binds are implicit identities and the new binds are identities too, the accessor remains absent. Otherwise Inlay writes a complete new matrix stream, leaving the old one intact.
2. Put all sets of one primitive in order and call `replace_influences`. Every set must span POSITION. Supply finite weights in the closed interval from zero to one. You own the sum tolerance, pruning and normalization.
3. Validate the edited model and read back the palette slot and node index. A wrapped joint index can pass a structural validator and still select the wrong bone.
4. Publish only after all edits succeed. Each call checks its input before mutation. For a sequence of calls, keep the source bytes and discard the working model if any step fails.

The writer supports dense unsigned byte or unsigned short JOINTS and dense float32 WEIGHTS, packed or
interleaved. It refuses overlapping storage, extended geometry, accessor bounds on edited streams, mismatched
skin instances, sparse writes and normalized weight writes. An index of 256 in a byte stream is an error.
Call `widen_joints(mesh, primitive, set)` explicitly to append a u16 stream and redirect that attribute.
The previous bytes stay intact. The call returns false for an existing u16 stream. For a final edit
use `influences_to_bytes` to patch the output while keeping the source borrowed. Use `replace_influences`
when more edits follow. Skin appends keep existing widths.

`triangles::legacy_primitives` accepts unordered sparse POSITION morph IDs and empty index streams for
legacy imports. Duplicate or out-of-range morph IDs still fail. Standard readers remain strict. Inspect
`tests/skin.rs` for executable examples of strided and multi-set edits.
