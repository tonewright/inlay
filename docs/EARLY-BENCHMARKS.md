# GLB benchmarks for 0.3 and 0.4

**Measurement record · 2026-12-26.** Earlier synthetic fixtures and baselines. See [current results](BENCHMARKS.md) for recent versions.

## Version 0.4

The Windows run used an Intel Core i9-13900KF and Rust 1.95.0. Each cell gives median Inlay / gltf-rs
microseconds. The paired harness alternated libraries over 15 batches and checked
results. All files are in memory. Edit timing ends after changing a mesh name. Assembly takes already encoded
chunks. These operations have different costs and cannot predict a complete export time.

| Operation | 300 packed | 60,000 packed | 60,000 strided |
| --- | ---: | ---: | ---: |
| Parse and rename | 3.61 / 8.63 | 3.66 / 8.79 | 3.60 / 8.57 |
| Open and read positions | 6.52 / 11.67 | 48.89 / 319.50 | 79.12 / 324.78 |
| Read indexed positions | 0.24 / 1.76 | 41.80 / 324.37 | 67.42 / 330.99 |
| Read triangle indices | 0.26 / 0.54 | 22.13 / 86.22 | 22.10 / 86.86 |
| Expand sparse morph | 0.13 / 1.49 | 23.52 / 285.88 | 23.74 / 287.07 |
| Assemble fresh | 0.15 / 0.15 | 274.02 / 267.49 | 491.02 / 497.45 |
| Assemble reused | 0.08 / 0.06 | 33.31 / 33.25 | 65.81 / 66.49 |

With 128 primitives, parse and rename took 23.29 / 76.62 µs and opening and reading positions took
58.04 / 75.47 µs. Small reused output favored gltf-rs by about 20 ns. For larger outputs, reusing
capacity mattered more than the choice of writer. Either library can lead on a repeat run.

On the strided fixture, opening `Editable` alone took 2.93 µs, seven heap requests and 19,740 peak bytes.
The existing `Parsed` took 21.72 µs, 371 requests and 59,440 peak bytes. It retains the serde_json API
for geometry operations. Borrowed framing allocated nothing. Contiguous output allocated once.

### Strided edits against Inlay 0.3

A separate paired release run compared `Parsed::write_positions` with revision `eceae28` on the same
60,000 strided vertices. A counting writer consumed the slices without disk I/O. Both versions included
parsing and checking the edit. The corresponding vector outputs matched byte for byte.

| Changed vertices | 0.4 (µs) | 0.3 (µs) | Writes in 0.4 | Writes in 0.3 |
| --- | ---: | ---: | ---: | ---: |
| One | 336.13 | 1,247.00 | 6 | 120,004 |
| All | 409.30 | 1,233.04 | 63 | 120,004 |

Trimming unchanged ends avoids revisiting most records for a localized edit. Batching interleaved
records limits calls for a full replacement. Peak heap for the full streamed edit was 96,368 bytes
excluding prepared input and replacement points. Direct vector output was 2.24× and 1.64× faster
respectively.

### Reading mesh names

The read-only name probe rotated three libraries over 15 batches of at least 8 ms. It verified identical
owned lists of optional mesh names. Inlay projects metadata, gltf-rs builds a typed JSON root, and ugltf
builds its document from a mutable copy of the JSON. All start with immutable GLB bytes. This measures
the cost of getting names, including the copy required for in-place parsing. The probe runs outside CI.

| Input | Inlay (µs) | gltf-rs (µs) | ugltf 0.0.1-beta (µs) |
| --- | ---: | ---: | ---: |
| 128 primitives | 15.65 | 69.58 | 93.66 |
| 300 packed | 2.59 | 8.02 | 13.29 |
| 60,000 packed | 2.70 | 8.27 | 13.49 |
| 60,000 strided | 2.76 | 8.25 | 13.68 |

## Version 0.3

### Synthetic geometry

The 0.3 harness used Rust 1.95. Each cell gives Inlay and gltf-rs microseconds per operation. Lower is faster. The two large inputs use the same positions and differ in stride.

| Operation | 300 packed | 60,000 packed | 60,000 strided |
| --- | ---: | ---: | ---: |
| Open and read positions | 12.67 / 20.69 | 140.28 / 488.78 | 239.99 / 530.66 |
| Positions from existing index | 0.60 / 2.54 | 167.91 / 628.94 | 253.73 / 504.33 |
| Read triangle indices | 0.52 / 1.13 | 46.88 / 213.10 | 45.69 / 198.90 |
| Expand sparse morph | 0.32 / 2.04 | 71.58 / 377.53 | 69.77 / 376.40 |
| Assemble pre-encoded GLB | 0.38 / 0.38 | 378.52 / 377.32 | 699.70 / 725.21 |

Opening and collecting 128 separate triangle primitives took 145.71 / 182.85 µs. All timed pairs passed the
output comparison. Assembly was close enough that a repeat can change the order. The strided reader copied matching-width float records directly.

The [separate allocation harness](../benches/allocations.rs) measured one 720,000-byte allocation for returned
positions at 60,000 vertices. For the packed model, peak live heap during the edit was about 3.22 MB for owned
output, 1.64 MB for direct output and 0.06 MB with a sink. The model and the replacement points were prepared
before measurement.
