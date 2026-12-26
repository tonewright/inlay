# GLB benchmark results

**Measurement record · 2026-12-26.** Timings are specific to each fixture, build and machine. Use the [measurement guide](PERFORMANCE.md) to repeat the current comparisons.

## Version 0.9

See the [gltf-rs comparison](../README.md#benchmarks-against-gltf-rs) for the default build.
The following comparison used revisions `22f3425` and `b55320047` without default features,
Rust 1.95 and one logical CPU on a Windows i9-13900KF. Each 60,000-vertex model used two
borrowed BIN pieces split at the second buffer view. The first held the position records.

| Operation | 0.8 median (µs) | 0.9 median (µs) | Median time saved |
| --- | ---: | ---: | ---: |
| Compare packed positions | 452.36 | 29.01 | 93.6% |
| Compare interleaved positions | 1,304.05 | 215.16 | 84.2% |
| Write packed positions to a vector | 1,048.88 | 645.35 | 38.5% |
| Write interleaved positions to a vector | 1,737.40 | 1,051.32 | 41.0% |

Both writers produced identical files. Both comparison operations accepted the same edit
and checked bytes outside the selected XYZ fields. Time saved is the median of five paired
percentage changes, calculated before combining runs. Packed parsing took 1.5% longer.
[Run the historical comparison](PERFORMANCE.md#compare-versions) to test another machine.

## Version 0.8

The 0.8 comparison used five paired runs. Visiting 4,616 nonzero deltas on a resolved sparse accessor used zero heap allocations.
The reusable geometry index peaked at 2,710 bytes on the 60,000-vertex ten-target fixture. Use [the historical comparison](PERFORMANCE.md#compare-versions) to rerun the older versions.

## Version 0.7

On the 60,000-vertex skin fixture the direct writer lowered measured peak live
heap from 3,851,957 to 1,932,061 bytes. Visiting the skin stream used 62 bytes of peak heap versus
1,440,062 for collection. These numbers exclude input data and application-owned results.
Compact IDs saved 9,232 bytes for a single new 4,616-row target in a 60,000-vertex mesh.

### Assembly from an owned BIN

Inlay 0.7 `glb::wrap_bin` takes a vector containing the encoded BIN. A producer can reserve the
final file length before filling the vector. Inlay moves the BIN inside that allocation. gltf-rs 1.4.1
receives the same owned vector and creates a separate output with `Glb::to_vec`. Both yield identical
contiguous files. Inlay 0.6 at `9ddb6fd` used `Frame::to_vec` for this comparison.

Each cell shows median microseconds for the new path / Inlay 0.6 / gltf-rs. The Windows probe used
Rust 1.95.0 on an i9-13900KF, with default Inlay features disabled. It rotated the order of the three
implementations over 21 batches and took the median of three runs under varying machine load.
The first row excludes preparing and dropping buffers. The second includes allocating, filling and
dropping the BIN and output. See [measurements](PERFORMANCE.md) for the in-tree end-to-end benchmark.

| Workload | 1.58 MB packed | 2.78 MB strided | 28.99 MB strided |
| --- | ---: | ---: | ---: |
| Assemble owned BIN | 322 / 579 / 583 | 556 / 1,019 / 1,012 | 6,071 / 10,265 / 10,384 |
| Stage BIN and assemble | 793 / 1,157 / 1,148 | 1,663 / 2,205 / 2,208 | 17,131 / 22,661 / 22,497 |

The ownership distinction matters. On the 2.78 MB fixture the same probe measured 785 / 779 µs
for a fresh vector from borrowed chunks and 166 / 166 µs for a separate reused output, Inlay / gltf-rs.
These cases use different memory and cache states. Prefer a separate reusable destination when available.
The 11.7 kB reused case still favored gltf-rs by 10 ns.

## Version 0.6

The paired Windows harness on an i9-13900KF with Rust 1.95 compared Inlay and gltf-rs 1.4.1.
For a separate 1,920,724-byte skinned input the same release harness measured the following.
Peak heap includes all live allocations inside the operation. Inputs and the caller's edit rows are excluded.

| Operation | Median µs | Peak bytes |
| --- | ---: | ---: |
| Decode JSON prefix into Value | 8.80 | 11,233 |
| Inspect triangle descriptors on an open model | 0.43 | 376 |
| Read one influence set | 507.19 | 1,440,062 |
| Parse and apply identical rows | 226.90 | 11,361 |
| Parse and change the first joint | 731.76 | 1,931,337 |
| Parse and append a joint with an explicit bind | 11.42 | 13,483 |

Both 0.5 and 0.6 used 99,587 peak bytes for the 128-primitive geometry index plus positions and
96,368 for the large strided stream. A no-op weight edit compares existing storage and retains the
borrowed BIN. A changed edit copies borrowed bytes once. These numbers include neither I/O nor
mesh name resolution. Expect run-to-run variance on a shared machine, especially for fresh allocations.

A separate release executable linked both 0.5 (`9e852fa`) and 0.6. For each of three runs it alternated
versions over 31 batches of at least 6 ms per operation on identical 60,000-vertex fixtures.
Median within-run changes in time ranged from −1.8% to +3.3% over 23 comparisons. Packed and strided
streaming changed by −1.1% and less than 0.1% respectively. The largest increases were skin reads
(+3.3%) and assembly into reused storage on the packed fixture (+3.2%). These results describe the
shared machine under load and do not establish that either release is faster on every workload.

## Version 0.5

The Windows run on an Intel Core i9-13900KF used the same compiler, alternating batches and fixtures
as 0.4. Machine load differed across runs. Compare libraries within each cell, in microseconds per
operation, Inlay / gltf-rs.

| Operation | 300 packed | 60,000 packed | 60,000 strided |
| --- | ---: | ---: | ---: |
| Parse and rename | 9.78 / 24.67 | 6.64 / 16.13 | 6.47 / 15.65 |
| Open and read positions | 11.67 / 18.47 | 125.97 / 463.15 | 173.29 / 471.18 |
| Read indexed positions | 0.56 / 2.38 | 111.98 / 452.91 | 160.64 / 459.71 |
| Read triangle indices | 0.51 / 1.09 | 43.71 / 189.59 | 48.87 / 197.48 |
| Expand sparse morph | 0.30 / 1.92 | 57.51 / 359.45 | 65.19 / 367.43 |
| Assemble fresh | 0.34 / 0.34 | 284.19 / 283.06 | 528.71 / 540.12 |
| Assemble reused | 0.17 / 0.17 | 76.46 / 74.91 | 146.47 / 146.06 |

The 128-primitive fixture took 75.83 / 141.96 µs to parse and rename and 111.79 / 137.24 µs to open and
collect positions. The large strided fixture kept the same peak heap for streaming all positions
(96,368 bytes) and one 720,000-byte allocation for reading them. The borrowed frame allocated nothing.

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
