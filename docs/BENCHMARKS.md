# GLB benchmark results

**Measurement record · 2026-12-29.** Timings are specific to each fixture, build and machine. Use the [measurement guide](PERFORMANCE.md) to repeat the current comparisons.

## Version 0.12

[Four paired runs](https://github.com/tonewright/inlay/actions/runs/52513862372) compared
`67fd6cd` with 0.11.0 at `76eb03e` on a shared Linux EPYC 9V74 worker using Rust 1.95.
Both builds shared a release binary with default features disabled. The fixture has 60,000
vertices. Times are medians in microseconds. Change is the median of paired percentages.

| Operation | 0.11 | 0.12 | Change |
| --- | ---: | ---: | ---: |
| Position edit preflight, 1 primitive | 0.5304 | 0.5071 | −5.0% |
| Position edit preflight, 100 primitives | 42.05 | 32.72 | −22.3% |
| Position edit preflight, 400 primitives | 174.92 | 144.37 | −18.0% |
| Visit packed positions | 108.29 | 13.08 | −87.9% |
| Visit positions, 32-byte stride | 133.85 | 47.61 | −64.4% |
| Compare position edits, 32-byte stride | 189.83 | 62.52 | −67.1% |
| Read indices from GeometryReader, 32-byte stride | 13.00 | 9.92 | −24.0% |
| Read one set of joints and weights | 279.15 | 200.20 | −28.3% |
| Parse, 32-byte stride | 25.53 | 25.71 | +0.8% |
| Assemble a fresh vector, 32-byte stride | 58.81 | 58.80 | +0.0% |
| Reuse a vector, 32-byte stride | 59.31 | 59.25 | −0.1% |

[Separate builds on four Linux workers](https://github.com/tonewright/inlay/actions/runs/52512501976)
showed how the same 32-byte comparison varied by CPU. Against 0.11 it took 70% less time
on EPYC 7763, 67% less on EPYC 9V74, 0.3% less on Xeon 6973P-C and 1.3% more on Xeon 8573C.
Against the previous 0.12 build at `bd5eaef`, Xeon 8573C took 5% longer.
On [two Windows workers](https://github.com/tonewright/inlay/actions/runs/52513924514),
comparisons at strides from 28 to 44 bytes stayed within 1.6% of that previous build.

For 400 primitives, preflight used one fewer allocation and 9,600 fewer peak bytes.
The visitor borrows aligned packed positions directly. For strided, unaligned or
sparse input it decodes blocks into stack storage. Both paths check finite values.
The [assembly comparison](../README.md#comparison-with-gltf-rs) uses the default features.
Exchanging the reusable buffers between runs reduces sensitivity to allocation placement.

### Selected rows and animated weights

Median of three [scaling runs](PERFORMANCE.md#measure-many-primitives-and-targets).
Reading every fourth skin row from 60,000 vertices took 49.11 µs with `gather_influences`
and 662.12 µs when decoding all rows into temporary arrays and then selecting.
Both paths start from resolved accessors with the destination allocated. Gathering
those rows and visiting implicit triangles each allocated zero bytes.

Two meshes shared a 1,000-key cubic weight sampler with 32 targets. Parsing and
remapping took 56.69 µs when both meshes kept the same two slots and
77.75 µs when the second mesh kept a different selection.
The shared case used 482,712 peak live bytes, including the parsed model.

### Parsing and position edits

[Three Linux workers](https://github.com/tonewright/inlay/actions/runs/52507014557)
ran six pairs each against 0.11.0. The candidate used the library sources at `56c10f6`.
Each column shows the median paired change on one shared worker. Negative means faster.
The [standalone builds](PERFORMANCE.md#isolate-parsing-and-edit-costs) used Rust 1.95
and verified 20,950,440 bytes of synthetic inputs and outputs before timing.

| 60,000 vertices | Xeon 8370C | Xeon 6973P-C | EPYC 9V74 |
| --- | ---: | ---: | ---: |
| Parse, 32-byte stride | -2.2% | -3.4% | -2.1% |
| Parse, edit and write, 32-byte stride | -2.0% | -0.9% | -0.8% |
| Parse, change last vertex and write, 1 primitive | -4.5% | +2.2% | -1.4% |
| Parse, change last vertex and write, 400 primitives | -35.8% | -29.9% | -33.6% |
| Parse, 4,000 primitives | +2.2% | -3.7% | +1.2% |
| Parse, change last vertex and write, 4,000 primitives | -9.3% | -5.6% | -8.6% |
| Preflight, 4,000 primitives in 4,000 BIN runs | -13.3% | -9.6% | -17.4% |
| Borrow, edit all and write, 4,000 primitives in 4,000 BIN runs | -4.9% | -3.5% | -0.2% |

[Inlining the parser](https://github.com/tonewright/inlay/actions/runs/52505905179)
alone cut median parse time for the 32-byte fixture by 5.9–6.7% across three workers.
The probe grew by 1,424 bytes. At 4,000 primitives even the direct JSON control varied
between builds. Small timing differences on shared workers are inconclusive.

A single edit skips bounds calculations for unchanged packed primitives. Changing
every vertex still updates every bound. With 4,000 primitives, splitting one BIN run
into 4,000 raised peak live heap from 14,405,693 to 14,565,693 bytes for vector output.
Both made 96,064 allocations. Streaming the split model to a sink peaked at 13,519,789 bytes.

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

See [0.3 through 0.7](EARLY-BENCHMARKS.md) for earlier measurements.
