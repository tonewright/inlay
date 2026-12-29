# GLB benchmark results

**Measurement record · 2026-12-28.** Timings are specific to each fixture, build and machine. Use the [measurement guide](PERFORMANCE.md) to repeat the current comparisons.

## Version 0.11

Median of three runs on one logical CPU of a Windows i9-13900KF with Rust 1.95.
Other builds were active. The [gltf-rs comparison](../README.md#comparison-with-gltf-rs)
uses six runs, swapping the two reused allocations in half of them.

### Skin editing

Each fixture splits 60,000 vertices across one mesh. Each set has four byte joint indices
and four float weights per vertex. Every first joint changes. Timings in milliseconds
include parsing, editing and writing a new vector. Preflight starts from the parsed file.
The [harness](../benches/scaling.rs) compares all output bytes and validates the result.
All columns use 0.11 without default features.

| Primitives | Sets | Preflight | Separate calls | Mutable batch | Direct batch |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 1 | 0.003 | 1.533 | 1.647 | 0.687 |
| 10 | 1 | 0.018 | 1.876 | 1.514 | 0.814 |
| 50 | 1 | 0.085 | 4.832 | 1.859 | 1.186 |
| 100 | 1 | 0.162 | 13.746 | 2.217 | 1.598 |
| 200 | 1 | 0.353 | 50.883 | 3.469 | 2.926 |
| 400 | 1 | 0.681 | 194.584 | 5.421 | 4.844 |
| 1 | 2 | 0.004 | 2.746 | 2.748 | 1.467 |
| 100 | 2 | 0.294 | 15.111 | 4.209 | 3.091 |
| 400 | 2 | 1.306 | 201.992 | 8.451 | 7.777 |

With 400 primitives and one set, preflight used 135,600 bytes of peak live heap.
Direct output used 2,168,112 bytes including the 2,120,112-byte GLB. The input file,
parsed document and replacement arrays were already available.

### One morph and indexed reads

The [version harness](PERFORMANCE.md#measure-many-primitives-and-targets) compares 0.11 against 0.10.0 at `18ebf9b`
with default features disabled. One vertex in thirteen moves. The isolated append column
excludes parsing and serialization. Each end-to-end pair checks identical GLB output.
Times are in microseconds.

| Record bytes | Append 0.10 | Append 0.11 | Full edit 0.10 | Full edit 0.11 |
| ---: | ---: | ---: | ---: | ---: |
| 12 | 318.7 | 130.0 | 930.0 | 726.6 |
| 32 | 308.4 | 122.9 | 1377.4 | 1187.7 |

The [geometry harness](../benches/geometry.rs) gathers 60,000 float32 positions
in a fixed permutation. Both paths allocate the result. The direct read avoids a
720,000-byte temporary. With caller storage, dense gathering allocated zero bytes.

| Record bytes | Decode then gather (µs) | Direct gather (µs) |
| ---: | ---: | ---: |
| 12 | 517.42 | 121.64 |
| 32 | 573.63 | 157.55 |

For the 2.78 MB fixture, writing a prepared frame into a reused vector took
91.00 µs with `write_to` and 91.55 µs using vectored writes.
Both destinations were in memory. These times exclude filesystem I/O.

## Version 0.10

Median microseconds across three paired runs on one logical processor of an i9-13900KF,
Windows, Rust 1.95, without default features. Other builds were active. The comparison
uses 0.9.0 (`05f46b8`) and the 0.10 working tree, with 60,000 vertices per model.
The output test parses the file, changes one point and writes a new vector.
The harness checks identical output before timing.

| Primitives | Preflight 0.9 | Preflight 0.10 | Edit and output 0.9 | Edit and output 0.10 |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 0.75 | 0.78 | 473.03 | 466.21 |
| 100 | 2,195.13 | 57.59 | 3,302.75 | 1,167.46 |
| 400 | 34,829.10 | 241.04 | 36,880.00 | 2,624.50 |

On 400 primitives, the separate scaling benchmark measured 226.45 µs for one BIN piece
and 226.50 µs for 400 pieces in preflight. Peak live heap for preflight was 69,776 bytes
in either case. A mesh copy plan used 39,968 bytes. Materializing its tables used
1,217,634 bytes including the plan. Binary views remained borrowed.

| Sparse targets | Separate 0.10 calls (µs) | One 0.10 batch (µs) |
| ---: | ---: | ---: |
| 10 | 71.90 | 43.60 |
| 100 | 1,347.10 | 513.10 |
| 200 | 3,823.40 | 1,037.10 |
| 400 | 12,852.80 | 2,403.10 |

Each target stores one displacement with a 32-bit vertex ID. The batch validates the
mesh once. The single-target path remains useful for individual changes. In the separate
history test, appending one dense target and writing 60,000 packed vertices took 980 µs
versus 913 µs in 0.9. With 32-byte records it took 1,482 µs versus 1,506 µs.

The [gltf-rs comparison](../README.md#performance) uses five paired runs with default
features. Fresh assembly of borrowed input ranged from 657 to 845 µs for Inlay and
728 to 873 µs for gltf-rs. Small differences in this workload are inconclusive.
See [how to reproduce the measurements](PERFORMANCE.md#measure-many-primitives-and-targets).

## Version 0.9

See the [current comparison](../README.md#performance) for the default build.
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

See [0.3 and 0.4](EARLY-BENCHMARKS.md) for the original synthetic fixtures and strided edits.
