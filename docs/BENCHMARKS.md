# Version 0.3 benchmark record

**Status — record · 2026-12-24.** Windows release comparisons against gltf-rs 1.4.1 on a shared machine. Use [the measurement guide](PERFORMANCE.md) to reproduce them. These are sample medians, with no ranking guarantee.

## Synthetic geometry

The [harness](../benches/geometry.rs) used the pinned Rust 1.95 toolchain. Each cell gives Inlay and gltf-rs microseconds per operation. Lower is faster. The two large inputs use the same positions and differ in stride.

| Operation | 300 packed | 60,000 packed | 60,000 strided |
| --- | ---: | ---: | ---: |
| Open and read positions | 12.67 / 20.69 | 140.28 / 488.78 | 239.99 / 530.66 |
| Positions from existing index | 0.60 / 2.54 | 167.91 / 628.94 | 253.73 / 504.33 |
| Read triangle indices | 0.52 / 1.13 | 46.88 / 213.10 | 45.69 / 198.90 |
| Expand sparse morph | 0.32 / 2.04 | 71.58 / 377.53 | 69.77 / 376.40 |
| Assemble pre-encoded GLB | 0.38 / 0.38 | 378.52 / 377.32 | 699.70 / 725.21 |

Opening and collecting 128 separate triangle primitives took 145.71 / 182.85 µs. All timed pairs passed the
output comparison. Assembly was close enough that a repeat can change the order. The original component loop
lost the strided read comparison. Copying each matching-width float record directly brought it ahead on this run.

The [separate allocation harness](../benches/allocations.rs) measured one 720,000-byte allocation for returned
positions at 60,000 vertices. For the packed model, peak live heap during the edit was about 3.22 MB for owned
output, 1.64 MB for direct output and 0.06 MB with a sink. The model and the replacement points were prepared
before measurement.

## Consumer cross-check

A separate optimized Windows probe used a common nightly-2026-10-05 toolchain for both libraries alongside
the host, with 15 rotating batches and no file I/O in the measured region. Only the timings are recorded.
The two inputs have 40,394 selected vertices and 20,562 stored changes in the selected sparse target.

| Operation | 22.36 MB Inlay / gltf-rs (ms) | 30.15 MB Inlay / gltf-rs (ms) |
| --- | ---: | ---: |
| Open and return local positions | 0.484 / 1.259 | 0.755 / 1.637 |
| Expand the selected sparse target | 0.060 / 0.345 | 0.060 / 0.335 |

`GeometryReader` builds a read-only index. The gltf-rs comparison decodes a typed document without schema
validation, borrowing the same BIN and returning the same positions. Materializing editable JSON, preserving
unknown fields, and checking every stored float are additional work. These results do not imply a lead for
those operations or for native export.
