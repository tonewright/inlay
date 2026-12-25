# Consumer comparisons

**Status — record · 2026-12-24.** An isolated Rust probe exercised the two consumer revisions in [provenance](PROVENANCE.md) with Inlay on Windows. The projects retained their existing dependencies.

## 0.9 compatibility

Disposable Windows builds of the existing Overtone GLB and Blender adapters passed 126 and 47 tests, respectively.
Five cases requiring private inputs were excluded. Three full mirror conversions and three target matching runs
matched the 0.8 bytes or complete mapping. The independent Blender 5.1.2 triangle round trip also passed.
Cadenza reproduced five saved GLBs and one CSV byte for byte with all 257 grid states clear.
These checks exercise existing call sites. The host dependency graph and pins remain unchanged.

## Procedure

1. Use the synthetic `Sample` triangle in Cadenza's `tests/fixture/mod.rs`. Serialize its starting model once through Overtone.
2. Read the resulting bytes with Inlay. Check byte identity before editing. Set the first vertex's X coordinate to 0.125 or −0.25 for a new minimum.
3. Read the Inlay result with Overtone. Compare the positions and the entire binary chunk to Overtone's own edit. Check the source against the Inlay edit with `check_position_changes`.
4. For supported Cadenza inputs, capture the edit against the same source, replay it and compare all output bytes with Inlay's.
5. Exercise the storage and naming variants below. Keep all models local. The standalone [regressions](../tests/geometry.rs) cover the corresponding format behaviors without either host.

| Input | Result |
| --- | --- |
| First X set to 0.125 | Cadenza replay matched Inlay exactly. Overtone's numeric bounds matched but its JSON spelled integer bounds as floats. |
| First X set to −0.25 | Bounds changed and all three models matched byte for byte. |
| Different node and mesh names | Overtone selected the node and Cadenza selected the mesh. Inlay used index zero. Cadenza replay matched Inlay exactly. |
| Morph target also used the position accessor | Inlay and Cadenza rejected the edit. The original host writer accepted it. |
| Two primitives with separate positions | Inlay and Overtone agreed on positions and all binary bytes. Cadenza required a single primitive. |
| 16-byte vertex stride with four extra bytes | Inlay and Overtone preserved the extra bytes. Cadenza required packed positions. |

No native game export, real garment, Blender run, timing result or production dependency switch is claimed.

## Consumer checks in 0.7

On Windows, full Overtone mirror conversions preserved every output byte for three private models.
Cadenza reproduced five saved GLBs and all 257 control rows. Check both JSON and BIN when comparing
hashes. One test caught signed zero in a morph maximum even though the entire BIN matched.
Use `append_position_rows` when generating a delta for each vertex and retaining signed zero matters.

## Consumer checks in 0.6

On Windows the Overtone migration based on `ef96f8a74` retained the native model hash test. Two local
model exports matched the original exporter byte for byte. The original host failed both skin regressions.
The adapter now preserves implicit identities and rejects joint 256 when the destination is one byte wide.
The overflow case previously passed structural validation with the wrong bone. Read back the selected joint.

An isolated Cadenza run against a 0.6 candidate matched five saved GLBs and all
257 control rows byte for byte. The host retained its mesh selection and replay checks. This covers the
tested inputs only. An explicit palette extension can change the number of appended matrix blocks.
A position edit with unchanged extrema may preserve source JSON that the older host rewrote.

## Independent inputs in 0.5

The [interoperability test](https://github.com/tonewright/inlay/blob/main/tools/comparison/tests/interoperability.rs) compares names, node references, parent links,
skin palettes, inverse binds, positions, UVs and triangle indices with gltf-rs when those fields occur.
It also verifies original bytes and identical position edits on eligible meshes.

1. Run `python tools/corpus.py` from the repository root. The [manifest](https://github.com/tonewright/inlay/blob/main/tools/corpus.sha256)
   pins 12 binary samples from [Khronos glTF Sample Assets](https://github.com/KhronosGroup/glTF-Sample-Assets/tree/6927e3f720516e33929f0361d564a2c075f4b3d2).
   Check each upstream model's license before redistribution. Downloads stay in `target/corpus`.
2. Run `cargo test --manifest-path tools/comparison/Cargo.toml --locked --test interoperability -- --ignored khronos`. All samples must pass.
3. Run `python tools/blender.py` with Blender on PATH or supply the executable path as the first argument.
   Two factory-startup processes export and import a synthetic triangle. Inlay translates local X by
   0.25 units. The final coordinates must agree to six decimal places and the winding must survive.

The 12 samples passed on Windows. Blender 4.5.9 and 5.1.2 both passed. An isolated Cadenza 3d94ea5
build with the editor feature disabled passed reference validation and 257 control states. The corrected,
controls and standalone outputs matched the consumer's reference bytes. The live consumer pin was unchanged.

## 0.2 follow-up

The same six synthetic cases reproduced the results above. An isolated Cadenza 8020076 adapter also passed
the 31 host and mesh-edit tests, the reference manifest, 381-move replay, and the 257-state control grid.
The corrected model, 13,478-offset controls and standalone output retained their expected hashes.
The adapter used shared storage validation for capture and full geometry validation for reference inspection.
Schema checks, fit identity, authored weight tolerance, topology digests and file publication stayed with the host.
See [performance](PERFORMANCE.md) for memory measurements.
