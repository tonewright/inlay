# Source credits

**Source record · 2026-12-28.** Inlay adapts Rust code and repository configuration from two Tonewright projects distributed under [GPL-3.0-or-later](../LICENSE). The source files retain their original copyright notices.

The tables identify the upstream revisions and the parts used in Inlay. These identifiers
refer to upstream history. Building or testing Inlay does not require either source tree.

## GLB reader and writer

The original modules were under `crates/formats/gltf/src`.

| Upstream revision | Adaptation |
| --- | --- |
| `90bd73acaf702efdcb0cfb328ea1ec0ef366a758` | Container, builder and reader from `glb.rs`, `bin.rs`, `chunk.rs` and `read/{parsed,accessor,accessor_tests,positions,mod}.rs`. Added range checks, single-buffer validation, custom IDs, indexed mesh selection and original-byte retention. |
| `ef96f8a74124f509d41a3f0ee7399ac837b25528` | Triangle inspection and palette edits from `read/primitive.rs` and `read/influences.rs`. |
| `6de201d6ee075ac7bc2cdd781d9bd939e0115edc` | Binary writer tests adapted to the checked builder. |
| `f75f7344ba1d2490f883537fcf4c82e09e1a70ff` | Row conversion and sampler access from `reframe.rs` and `played.rs`. |
| `7beb39d9370d450e0c63218b507160778736da5e` | Samplers, inverse binds, morphs and storage tables in 0.8. |
| `c06f30c32b35530fa82322230571513e02091671` | Segmented output and mesh assembly in 0.9. |
| `df36c15e7fcdd8140c4a5896d3f670f0e32ecf76` | Mesh copying, per-instance counts and named morph slot selection in 0.10. |

## Geometry editing

| Upstream revision | Adaptation |
| --- | --- |
| `3f9077a8addaaeeaf630855bbb24689a9dbee41a` | Storage isolation, comparisons and bounds from `src/surface.rs`, extended to interleaved records and multiple primitives. Also the license, repository guides, contribution rules, CI workflow, dependency policy, Git settings, PR template and Rust toolchain. |
| `8020076ac35b3ab388f4c2e75f4af873ad877fd7` | Storage checks and sparse position morphs from `src/geometry.rs` and `src/shape.rs`. |
| `dff220ed991045dc08e5a07cf9d8773255cf7031` | Accessor count checks in 0.8. |
