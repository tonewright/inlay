# Source and license record

**Status — record · 2026-12-24.** The initial extraction adapts GPL-3.0-or-later code and project conventions from two Tonewright repositories. Original copyright notices are retained.

| Source | Material and changes |
| --- | --- |
| Overtone · `90bd73acaf702efdcb0cfb328ea1ec0ef366a758` · `crates/formats/gltf/src` | `glb.rs`, `bin.rs`, `chunk.rs`, `read/{parsed,accessor,accessor_tests,positions,mod}.rs`. Removed game types and mesh dependencies. Added checked ranges, single-buffer validation, generic IDs, mesh selection by index and original-byte retention. |
| Cadenza · `3f9077a8addaaeeaf630855bbb24689a9dbee41a` · `src/surface.rs` | Adapted position storage isolation, unchanged-data comparison and bounds calculation for strided records and multiple primitives. |
| Cadenza · same revision | License, repository guides, contributor rules, CI workflow, dependency policy, Git settings, PR template and Rust toolchain adapted for this library. |

Contributions use [GPL-3.0-or-later](../LICENSE). The tests construct their own geometry.
