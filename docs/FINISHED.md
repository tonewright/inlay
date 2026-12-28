# Assemble and reuse a segmented GLB

**Inlay 0.10 · 2026-12-28.** Combine meshes and write the same model repeatedly without joining the binary segments or serializing the JSON on every write.

## Build one mesh and write it twice

1. Build attributes and any indices in a local `Bin`. Each accessor ID belongs to that builder.
2. Pass the mesh and local builder to `append_mesh` on your output builder. The mesh now refers to the combined table.
3. Pass your root without storage tables to `finish_glb`. Validate the resulting scene at the level you need.
4. Call `size` to reserve a vector or `write_to` directly for a buffered sink. Discard partial output on error.

The example uses `serde_json` for the root document. Add `serde_json = "1"` to your dependencies.

```rust
use inlay::{Bin, Dimensions};
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut part = Bin::default();
    let pos = part.floats(Dimensions::Vec3, 3, |p| {
        p[3] = 1.;
        p[7] = 1.;
    })?;
    part.bound(pos, &[0., 0., 0.], &[1., 1., 0.])?;
    let mut mesh = json!({"primitives":[{"attributes":{"POSITION": pos}}]});
    let mut output = Bin::default();
    output.append_mesh(&mut mesh, part)?;
    let glb = output.finish_glb(json!({
        "asset":{"version":"2.0"}, "meshes":[mesh],
        "nodes":[{"mesh":0}], "scenes":[{"nodes":[0]}], "scene":0
    }))?;
    glb.parsed().validate()?;
    let mut bytes = Vec::with_capacity(glb.size()?);
    glb.write_to(&mut bytes)?;
    glb.write_to(&mut std::io::sink())?;
    assert_eq!(bytes.len(), glb.size()?);
    Ok(())
}
```

See the [executable regression tests](../tests/segmented.rs) for mixed borrowed and owned segments, index padding and failures.

## Borrow, move or copy the model

| Operation | Cost and lifetime |
| --- | --- |
| `Glb::new(document, payload)` | Takes trusted matching parts from `Bin::finish`. Does no validation. |
| `size`, `write_to` | First use caches JSON. Later calls share that cache. The writer emits runs and padding without joining the BIN. Size includes both chunk headers when the BIN exists. |
| `parsed()` | Borrows the document and bytes. Allocates segment descriptors and offsets. Mutating this reader leaves the finished model unchanged. |
| `into_parsed()` | Moves the document and pieces. Borrowed inputs retain their original lifetime. |
| `into_owned()` | Moves owned buffers and any cache. Copies borrowed data. Chain with `into_parsed()` for an independent reader. |
| `into_parts()` | Returns the document and payload for custom serialization. Drops cached JSON. |

A finished model uses the builder’s serialization. Use `Parsed::of` for byte-preserving round trips of existing files.
A view must fit one piece. `Chunk::at` rejects reversed ranges and requests crossing pieces. Implicit padding is emitted by `runs`.

## What append checks

`append_mesh` checks local references in attributes, indices and morph targets, the rebased IDs and the combined binary size.
On error the destination builder and mesh retain their previous contents. The local builder is consumed.
Use core, unextended data. The operation rejects extensions on the mesh, primitives and incoming accessors.
It also rejects incoming parts copied from extended views, including after ownership conversion or another append.
The lower-level `copied_view` carries stride and target only. Reference error paths start at the incoming mesh.
Material IDs, extras, semantic meaning and scene references stay with the caller. Validate the complete model separately.
Use `append` and `bin::rebase` separately when a part contains several meshes.

## Copy a mesh

`mesh_copy` checks the mesh’s core references, sparse order and view layouts before allocating
output tables. Use `byte_length` to budget padded BIN bytes. A view shared by several accessors
counts once per plan. Each source view must fit inside one BIN piece.

```rust
fn copy<'a>(source: &'a inlay::Parsed<'_>, output: &mut inlay::Bin<'a>)
    -> Result<serde_json::Value, inlay::ReadError>
{
    let (mut mesh, part) = source.mesh_copy(0)?.into_parts()?;
    output.append_mesh(&mut mesh, part)?;
    Ok(mesh)
}
```

`into_parts` clones mesh and accessor metadata, retains view names and extras, and borrows
the original view bytes. Repeated references share one output accessor. A failed plan leaves
the source and destination unchanged. The copy rejects extensions on copied objects and
unordered sparse indices. The legacy triangle reader remains available for inspection.

Copy or remap materials, required extension declarations, skins and node overrides separately.
For metadata that refers to other objects by ID, update those IDs in your application.
Validate the resulting document before saving.

## Edit or compare

Use `write_positions` for a sink and `positions_to_bytes` for a vector. Packed edits send unchanged runs and replacement rows directly.
Strided edits reuse a block of up to 32 KiB. `check_position_changes` compares unchanged bytes even if the two models use different segment boundaries.
Scratch space also depends on metadata and primitive count. `with_positions` still materializes mutable storage.
See [performance](PERFORMANCE.md) and [the format contract](FORMAT.md) for limits.
