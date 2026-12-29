# Editing skin weights and inspecting triangles

**Inlay 0.12 · 2026-12-29.** A joint index selects a slot in the skin’s palette. The value in that slot identifies a node.

## Read the source

1. Call `Parsed::validated` to check supported geometry, or `Parsed::of_with_limits` and then `validate` to set budgets.
2. Choose a mesh index and call `instances(mesh)` to find the nodes that use it. Inspect each node’s skin. Every instance of a mesh sees changes to its attributes.
3. Use `triangles(mesh)` to read primitive descriptors. `attributes(None)` enumerates base semantics and accessor indices. `attributes(Some(target))` enumerates a morph target. Use `custom` for names beginning with an underscore.
4. Call `attribute` for a single optional stream or `sets("TEXCOORD_", limit)` for consecutive numbered streams. Check application-specific meanings yourself.
5. Call [`visit_triangles`](STREAMS.md#visit-complete-faces) to stream whole faces or `corner_vertices` to collect their indices. Both support indexed and implicit triangles.
6. Read `skin_joints(skin)` for the palette. If it returns `[8, 3, 12]`, joint slot `1` refers to node `3`.
7. Call `influence_set_count()` on the primitive. It checks that JOINTS and WEIGHTS are paired and numbered from zero without gaps. An unskinned primitive can have zero pairs. A checked primitive returns the count directly.
8. Call `influence_set(mesh, primitive, set, palette.len())` once per pair. Each set contains four lanes per vertex, including zero weights.

## Edit an entire mesh

Call `check_skin_edit(mesh, skin)` before computing new weights. It checks layouts and storage
ownership without reading the current values. Use `validate` to check those values. Supply one
entry per primitive, each containing all sets in numeric order.

```rust
use inlay::{InfluenceSet, JointPolicy, Parsed, ReadError};

fn write(file: &Parsed<'_>, sets: &[Vec<InfluenceSet>]) -> Result<Vec<u8>, ReadError> {
    file.mesh_influences_to_bytes(0, 0, sets, JointPolicy::Widen)
}
```

Choose `Preserve` to reject a joint that cannot fit. Choose `Widen` to append u16 streams
for affected sets. Neither option narrows existing u16 streams. Use `replace_mesh_influences`
when more edits follow. Both writers validate the complete batch before changing the model.
The total size of promoted joint streams must fit `Limits::decoded_bytes`.

## Edit one primitive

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
legacy imports. Duplicate or out-of-range morph IDs still fail. Standard readers remain strict. See
[the skin tests](../tests/skin.rs) for executable examples of strided and multi-set edits.
