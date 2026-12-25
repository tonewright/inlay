# Source and license record

**Status — record · 2026-12-24.** The initial extraction adapts GPL-3.0-or-later code and project conventions from two Tonewright repositories. Original copyright notices are retained.

| Source | Material and changes |
| --- | --- |
| Overtone · `f75f7344ba1d2490f883537fcf4c82e09e1a70ff` · `crates/formats/gltf/src` | Adapted row conversion and sampler access from `reframe.rs` and `played.rs`. Coordinate transforms and playback policy stay in Overtone. |
| Overtone · `90bd73acaf702efdcb0cfb328ea1ec0ef366a758` · `crates/formats/gltf/src` | `glb.rs`, `bin.rs`, `chunk.rs`, `read/{parsed,accessor,accessor_tests,positions,mod}.rs`. Removed game types and mesh dependencies. Added checked ranges, single-buffer validation, generic IDs, mesh selection by index and original-byte retention. |
| Cadenza · `3f9077a8addaaeeaf630855bbb24689a9dbee41a` · `src/surface.rs` | Adapted position storage isolation, unchanged-data comparison and bounds calculation for strided records and multiple primitives. |
| Cadenza · same revision | License, repository guides, contributor rules, CI workflow, dependency policy, Git settings, PR template and Rust toolchain adapted for this library. |
| Overtone · `ef96f8a74124f509d41a3f0ee7399ac837b25528` · `crates/formats/gltf/src/read` | Adapted triangle inspection from `primitive.rs` and palette editing behavior from `influences.rs`. Name selection and weight policy stay in Overtone. |
| Overtone · `6de201d6ee075ac7bc2cdd781d9bd939e0115edc` | Adapted portable binary writer tests to the checked builder. |
| Cadenza · `8020076ac35b3ab388f4c2e75f4af873ad877fd7` | Adapted generic storage checks and sparse position-target append from `src/geometry.rs` and `src/shape.rs`. Kept policy, source digests and publishing in the consumer. |

The 0.8 APIs adapt sampler, bind, morph and storage-table handling from Overtone `7beb39d9370d450e0c63218b507160778736da5e` and accessor preflight from Cadenza `dff220ed991045dc08e5a07cf9d8773255cf7031`. Both consumers retain their application policies.

The 0.9 finished model and mesh assembly APIs adapt the segmented writer and append sequence in Overtone `c06f30c32b35530fa82322230571513e02091671`. The library leaves custom member order, seals and naming to callers.

Contributions use [GPL-3.0-or-later](../LICENSE). The tests construct their own geometry.
