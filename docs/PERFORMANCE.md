# Measuring GLB operations

**Status — record · 2026-12-24.** This guide describes the 0.2 allocation behavior and comparable measurements. Run the synthetic benchmarks locally to assess your workload.

## Choose an output path

| API | Main memory cost |
| --- | --- |
| `Parsed::of` | Owned JSON tree, borrowed BIN and original file. |
| `Parsed::validated` | Also allocates accessor and hierarchy tables. Skin and triangle checks use fixed-size blocks. Validation scans stored sparse deltas without expanding their implicit zeros. |
| `Accessor::floats`, `integers`, `index_range` | Reuse caller storage. Nonzero range starts use binary search on validated sparse IDs. Reuse an accessor across windows. |
| `Accessor::values` | Dense f32 output. `values_with_limit` accepts an explicit byte cap. The default 256 MiB cap applies per checked numeric output, not to total process memory. |
| `with_positions` | Keeps the edited model available. The first changed position makes the BIN owned. Serializing to a vector later also allocates the output file. |
| `positions_to_bytes` | Allocates a final vector and emits unchanged ranges and replacements directly. Packed records copy in bulk. Strided edits emit many small runs. |
| `write_positions` | Emits the same runs to a writer. Use a buffered sink. Segmented builder input can require joining the pieces. |
| `append_position_morph` | Collects moved vertices and appends aligned pieces. Existing BIN data stays in place. |
| `write_to` | Writes existing segments without joining them. A modified JSON tree requires a serialized string. |

## Reproduce the synthetic run

1. Run `cargo bench --locked --bench geometry` on an idle machine with the pinned toolchain.
2. Compare median microseconds across 11 batches of at least 8 ms. The [harness](../benches/geometry.rs) checks output equality before timing. It uses 300 and 60,000 vertices with ten sparse targets and 12-byte or 32-byte records.
3. Read throughput as logical MiB/s. Parsing uses JSON bytes, validation and edits use file bytes, dense reads use decoded bytes and moved-only reads use stored ID and delta bytes. Timings include output allocation and drop. File I/O is excluded.
4. Record machine load, revision, toolchain and input sizes for comparisons. Host profiling should also compare peak working set and hashes for the complete operation.

## Windows consumer observations

An isolated release comparison against `320d2bd` used two local inputs of 22.36 and 30.15 MB.
In each of 15 batches the order rotated and alternated. Timings are medians in milliseconds.
Only the measurements are recorded here. Host inputs stay outside the repository.

| Operation | 22.36 MB before | After | 30.15 MB before | After |
| --- | ---: | ---: | ---: | ---: |
| Resolve every sparse accessor and collect its stored changes | 15.22 | 4.28 | 19.59 | 6.00 |
| Parse and edit packed positions into a new GLB | 15.23 | 9.00 | 19.18 | 11.49 |

The sparse reader previously looked up the JSON count for every index. Resolving it once made the check linear
in raw index work. Results matched for every stored change. The direct edit avoided a second full BIN allocation.
Seven paired Cadenza replay runs with the same expected output had median peak working sets of 94.93 and 66.29 MiB.

These results apply to the measured operations. Sparse expansion and full validation have different costs.
Typed metadata omits most fields, while the editable path retains the entire tree. Strided direct output can
be slower than an owned edit because it must interleave short writes. Use the workload you actually ship.
