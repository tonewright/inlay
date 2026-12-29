# Streaming geometry and animation

**Inlay 0.12 · 2026-12-29.** Read geometry in blocks, reuse validated accessors and load selected animation tracks.

## Gather triangle corners

Use `Accessor::gather_floats` when an index list selects rows in a different order.
Repeated indices produce repeated rows. The output must match the number of indices.
The reader checks the full list before writing and applies the same normalization,
zero padding and truncation rules as `floats`.

```rust
fn uvs(p: &inlay::triangles::Primitive<'_>) -> Result<Vec<[f32; 2]>, inlay::ReadError> {
    let Some(uv) = p.attribute("TEXCOORD_0")? else { return Ok(Vec::new()) };
    let ids = p.corner_vertices()?;
    let mut out = vec![[0.; 2]; ids.len()];
    uv.gather_floats(&ids, &mut out)?;
    Ok(out)
}
```

Use `gather_integers` for raw unsigned components. Use `gather_influences` to read
JOINTS and WEIGHTS together. Supply one four-lane output row per requested index
in each slice. The reader checks the layout, lengths, indices and scratch budgets
before changing either slice. It preserves unused joint lanes and decodes normalized
weights. Use `visit_influences` if you need every lane checked against a palette.

## Visit complete faces

Call `visit_triangles` on a primitive from `Parsed::triangles`. It returns the face
count. Pass zero for local indices or the primitive’s base for concatenated positions.
The visitor checks local indices in blocks and checks each offset before delivering the face. Discard partial results on failure,
including a callback error or a vertex offset that exceeds `u32`.

```rust
fn faces(file: &inlay::Parsed<'_>, mesh: usize) -> Result<Vec<[u32;3]>, inlay::ReadError> {
    let mut out = Vec::new();
    for p in file.triangles(mesh)? {
        let base = u32::try_from(p.base)
            .map_err(|_| inlay::ReadError::Unsupported("vertex offset exceeds u32".into()))?;
        p.visit_triangles(base, |face| { out.push(face); Ok(()) })?;
    }
    Ok(out)
}
```

## Inspect geometry repeatedly

1. Open a file with `Parsed::of_with_limits`. Use `check_accessor_counts(maximum)` for a separate, inclusive cap on each logical row count. A sparse accessor can describe more rows than there are bytes in the file.
2. Call `checked_geometry()` to perform the same checks as `validate()` and retain the resolved table. Add `validate_references()` for materials, images and animation channels. See [validation levels](VALIDATION.md).
3. Read `skins()` for joint and explicit matrix counts. Use `primitives(mesh)` and look up attributes, indices and target semantics. A missing attribute returns `None`. Use the visitors for bounded reads. A later error invalidates partial application output.
4. Drop the index before editing the model. The borrow prevents a stale index after a document or buffer edit. Use ordinary validation for a single pass.

```rust
use inlay::{Parsed, ReadError};

fn changed_vertices(file: &Parsed<'_>, mesh: usize) -> Result<usize, ReadError> {
    let checked = file.checked_geometry()?;
    let mut count = 0;
    for primitive in checked.primitives(mesh)? {
        if let Some(rows) = primitive.target(0, "POSITION") {
            rows.visit_moved(|_, _| { count += 1; Ok(()) })?;
        }
    }
    Ok(count)
}
```

`visit_moved` skips zero deltas including explicit signed zeros. It visits sparse-only data in storage order and overlays a mixed stream on the base in vertex order. Use `try_moved` to preserve explicitly stored zero rows on a sparse-only stream. Ordinary visitors use fixed scratch space. A legacy unordered sparse override on a dense base requires a single budgeted dense decode.

`visit_pairs` checks matching counts and exact lane widths before the first block. Use `influence_rows` with integer joint slots and caller-owned output slices. Palette checks and weight validity are part of `visit_influences`. Check weight sums and decide how to handle invalid data in your application.

## Read selected animation tracks

1. Use `animation_channels(animation)` for strict clocks, target checks, legal formats and complete key counts. Since 0.8, `Channel` includes `sampler`. Add it to older struct literals or use `..` in patterns.
2. Create `samplers(animation, bytes)` with a total budget for decoded float arrays. Call `load_clock(sampler)` for timing alone. Call `load(sampler)` on each selected track. Inputs and outputs shared by several tracks are charged once. Budget any retained application frames separately.
3. Call `track(sampler, property)`. Use `Property::transform` for translation, rotation or scale and `Property::Weights(n)` for a known morph count. A short or oversized output is an error. Each cubic key exposes both tangents separately from its value.
4. Iterate `keys()` or call `key_at(seconds)` to find the preceding key with endpoint clamping. The selective reader allows legacy unordered times in file order. Lookup rejects unordered clocks. Your code evaluates interpolation.

## Build a clip

Pass nonempty, increasing sample times in seconds and a slice of `AnimationChannel` to `Bin::animation`. Components use float32 in glTF order. Cubic records contain the incoming derivative, value and outgoing derivative. Supply one channel per node and property. The operation appends the clip's streams atomically and returns an animation object for your root.

Use [`Bin::finish_glb(root)`](FINISHED.md) to add storage tables to a root without them. Call `glb.parsed().validate_references()` after validating geometry to check the animation channels. Use `Bin::finish` if you need the JSON and payload separately. The [stream tests](../tests/streams.rs) exercise this path with shared clocks, selective reads and budget errors.
