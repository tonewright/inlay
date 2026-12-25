# Measuring GLB operations

**Status — record · 2026-12-25.** This guide describes allocation behavior and comparable measurements. Run the synthetic benchmarks locally to assess your workload.

## Choose an output path

| API | Main memory cost |
| --- | --- |
| `GeometryReader::of` | Compact geometry tables and a borrowed BIN. Single-primitive position reads allocate only their returned coordinates. |
| `Editable::of` | Full sonic-rs tree and borrowed BIN. `bytes` borrows the untouched file. Mutable access requires fresh JSON on output. |
| `glb::Frame::new` | Borrows encoded chunks and stores headers inline. `slices` and `write_to` need no output allocation. `to_vec` allocates once. `assemble_into` clears the vector and reuses capacity. |
| `glb::wrap_bin` | Replaces an owned BIN with a GLB. With capacity for the whole file it shifts the payload in place, writing the header, JSON and padding into the same allocation. Otherwise it copies into a fresh vector once. |
| `Parsed::of` | Owned JSON tree, borrowed BIN and original file. |
| `Parsed::validated` | Also allocates accessor and hierarchy tables. Skin and triangle checks use fixed-size blocks. Validation scans stored sparse deltas without expanding their implicit zeros. |
| `Accessor::floats`, `integers`, `index_range` | Reuse caller storage. Nonzero range starts use binary search on validated sparse IDs. Reuse an accessor across windows. |
| `Accessor::values` | Dense f32 output. `values_with_limit` can tighten the reader cap. The default 256 MiB cap applies per checked numeric output, not to total process memory. |
| `replace_influences` | Borrowed BIN stays borrowed on a byte-identical edit. A changed edit copies borrowed storage once and reuses owned storage. Input arrays cost 24 bytes per vertex per set. |
| `append_joints` | Checks the palette once per batch. A new explicit matrix stream costs 64 bytes per joint plus temporary storage and leaves the original BIN prefix in place. |
| `prefix_json` | Borrows the padded JSON block. Output allocation depends on the selected Serde type. `read_json` also allocates the padded block. |
| `with_positions` | Keeps the edited model available. The first changed position makes the BIN owned. Serializing to a vector later also allocates the output file. |
| `positions_to_bytes` | Allocates a final vector and emits unchanged ranges and replacements directly. Packed records copy in bulk. Only the span between the first and last changed records needs patching. |
| `write_positions` | Streams unchanged ranges directly and batches large interleaved edits in a reusable 32 KiB block. Use a buffered sink. Segmented input streams directly. |
| `edit_rows` | One BIN copy, view and reference tables per batch and fixed-size rows on the stack. |
| `influences_to_bytes` | Write one GLB and patch the destination. No editable BIN copy. |
| `visit_indices`, `visit_positions`, `visit_influences` | Fixed-size blocks and metadata. The caller budgets any collected results. |
| `append_position_rows`, `append_sparse_morph` | Stage nonzero rows from an iterator or supply a sorted slice directly. |
| `append_position_morph` | Collects moved vertices and appends aligned pieces. Existing BIN data stays in place. |
| `write_to` | Writes existing segments without joining them. A modified JSON tree requires a serialized string. |

## Reproduce the synthetic run

1. Run `cargo bench --locked --bench geometry` on an idle machine with the pinned toolchain.
2. Compare median microseconds across 11 batches of at least 8 ms. The [harness](../benches/geometry.rs) checks output equality before timing. It uses 300 and 60,000 vertices with ten sparse targets and 12-byte or 32-byte records.
3. Read throughput as logical MiB/s. Parsing uses JSON bytes, validation and edits use file bytes, dense reads use decoded bytes and moved-only reads use stored ID and delta bytes. Timings include output allocation and drop. File I/O is excluded.
4. Record machine load, revision, toolchain and input sizes for comparisons. Host profiling should also compare peak working set and hashes for the complete operation.

## Differential measurements in 0.7

See the [benchmark record](BENCHMARKS.md) for paired timings and allocation measurements.

Run `cargo bench --locked --manifest-path tools/comparison/Cargo.toml --bench geometry` for the separate harness. It compares Inlay with the gltf-rs `gltf` crate pinned to 1.4.1. Each pair checks
output equality first. The harness alternates the order over 15 batches of at least 5 ms, then reports median
microseconds and the ratio of gltf-rs time to Inlay time. A ratio above one means Inlay took less time.
The 128-primitive case measures table and small-primitive overhead. Record sizes for the other three cases
are 12, 12 and 32 bytes respectively.

- **Parse and rename** parses the full JSON with `Editable::of` or `Glb::from_slice` and a typed
  `gltf::json::Root` with names enabled. Both borrow the BIN, change the first mesh name and observe
  the result. Neither performs full schema validation or serialization. Inlay also retains unknown
  fields. Use the separate `Parsed` row for the existing serde_json geometry editor.
- **Index and read** compares `GeometryReader` against `Glb::from_slice` plus a typed `Document` without
  validation. Both borrow the binary input and return all positions. The indexed projection skips unrelated
  JSON. Full editable parsing and full geometry validation are separate workloads.
- **Read** starts with both documents already indexed. Indices include range checks in Inlay. The morph
  benchmark expands the same sparse accessor into a flat float32 vector in each implementation.
- **Assemble** gives both writers the same pre-encoded JSON and BIN blocks. Expect memory-copy costs to
  dominate. This comparison excludes mesh generation and JSON serialization. Fresh output uses
  `to_vec` on each side. Reuse compares `Frame::assemble_into` with `Glb::to_writer` into cleared
  vectors of sufficient capacity. Both include writing the header, payloads and padding.
- **Stage BIN + assemble** models a producer that builds an owned binary chunk before framing it.
  Both sides allocate a vector with capacity for the entire file and copy the same BIN into it.
  Inlay calls `wrap_bin`. gltf-rs takes the owned BIN and calls `Glb::to_vec`. Both return the same
  contiguous bytes. The allocation benchmark measures just the wrap after preparing the input.

If you already own the BIN vector and can consume it, use `glb::wrap_bin(json, &mut bin)`.
When building the BIN, request `glb::length(json.len(), bin_len)?` bytes of capacity up front.
An exact fit works. If you have a borrowed slice, stay with `Frame`. Copying a borrowed slice
into a new vector just to wrap it adds work. If the destination accepts slices, `Frame::slices`
avoids moving the BIN entirely.

Run `cargo bench --locked --bench allocations` separately. It counts current-thread heap requests, total
requested bytes and peak live bytes during each operation, excluding prepared inputs. These values differ
from process working set. The large edit cases require a lower peak for direct than owned output and less
than one output file of heap for streaming. CI saves the two reports, CPU and compiler information in
`geometry-metrics` for each run. Shared runner timings are observations, with no speed threshold.

## Windows consumer observations from 0.2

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
Typed metadata omits most fields, while the editable path retains the entire tree. Measure the layouts and edit patterns you actually ship.

## Segmented output in 0.9

The [finished model guide](FINISHED.md) covers allocation and ownership. The allocation benchmark measures packed and
strided segmented writes separately from output-vector allocation. It also checks allocation-free cached size and
write calls against a sink. The integration test compares peak scratch at 300 and 60,000 packed vertices with the
same metadata layout. A larger JSON document, additional primitives or a growing sink can cost more.

The five-run 0.9 measurements in the README use candidate `95c63c7`, before review tightened mesh-append diagnostics and optimized triangle checks.
On a separate 600,000-vertex, 19.2 MB skin fixture with two pieces, changing one position and writing to
a sink took 12,337 bytes of peak live Rust heap in 0.9 and 19,211,841 in 0.8. Comparing two prebuilt
segmented readers of the same model took 192 bytes and 38,400,232 bytes respectively. Inputs and
replacement points were prepared before measurement. On the 128-mesh fixture the cached size and
sink write took zero allocations. Borrowing the finished reader took two allocations for descriptors and offsets.

## Compare versions

Run `cargo bench --locked --bench geometry` first to cache dependencies. Run `python tools/history.py --runs 5`
with full repository history. Each comparison builds the working tree and one pinned archive in the
same release executable without default features. The baselines cover 0.6 with owned BIN assembly, 0.7 and 0.8. No registry benchmark library or consumer checkout is needed.
Each pair checks its result and alternates 15 batches of at least five milliseconds, reporting median
microseconds per operation. Parsing and validation return the BIN length after checking the fixture
documents once. The last column divides historical time by current time. Use several runs on the same
hardware and report variability. CI archives a single run per baseline as a diagnostic only.
