# Verify a GLB round trip

**Inlay 0.10 · 2026-12-28.** Run these checks from the repository root. The first three use generated geometry. The optional checks use independent readers and writers.

## Check a position edit

1. Run `cargo run --locked --example workflows`. The [example](../examples/workflows.rs) edits one vertex, reopens the file and checks the replacement coordinates and unrelated bytes.
2. Run `cargo test --locked --test generated`. The [generated cases](../tests/generated.rs) check byte preservation across layouts and sparse targets.
3. Run `cargo test --locked --test segmented`. The [segmented tests](../tests/segmented.rs) exercise padding, split buffers, cached output and failed mesh appends.

For your own file, compare an untouched `Parsed::of` round trip with the original bytes.
After a position edit, reopen the output with `Parsed::validated` and compare `positions(mesh)`
with the intended coordinates. Then call `source.check_position_changes(&output, mesh)`.
This last check allows position bytes and their bounds to change. It cannot tell whether the
new coordinates are correct. See [editing guarantees](FORMAT.md#editing-and-fidelity).

## Compare with gltf-rs

1. Run `python tools/corpus.py`. It downloads 12 [Khronos samples](https://github.com/KhronosGroup/glTF-Sample-Assets/tree/6927e3f720516e33929f0361d564a2c075f4b3d2) to `target/corpus` and checks their [hashes](https://github.com/tonewright/inlay/blob/main/tools/corpus.sha256).
2. Run `cargo test --manifest-path tools/comparison/Cargo.toml --locked --test interoperability -- --ignored khronos`. The [test](https://github.com/tonewright/inlay/blob/main/tools/comparison/tests/interoperability.rs) must pass for all samples.

A cached file must match its pinned SHA-256 digest. The downloader retries a temporary
failure up to three times. A complete download with the wrong digest fails immediately.

The test compares names, node references, parent links, skin palettes, inverse binds, positions,
UVs and triangle indices where present. It also checks unchanged output and identical position edits
on eligible meshes. Each downloaded sample retains its upstream license.

## Export and import with Blender

1. Install Blender with its glTF importer and exporter.
2. Run `python tools/blender.py`. If Blender is outside your search path, pass the executable path as the first argument.
3. Check that the command exits successfully. Blender exports a triangle, Inlay shifts local X by 0.25 units and a second Blender process reads the result. The script checks coordinates to six decimal places and verifies the face orientation.

Both optional checks run in CI. The library test suite needs neither Blender nor the Khronos samples.
