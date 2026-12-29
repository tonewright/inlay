# Changelog

**Release history · 2026-12-29.** Changes to the Git version of Inlay.

## 0.12.1

The public API is unchanged. Match `ReadError` variants for control flow. [Message text and field locations](docs/VALIDATION.md#handle-errors) are more specific.

- Format errors on one line and escape control characters without changing JSON pointers or I/O sources.
- Report JSON parser locations consistently and preserve the failing accessor field during storage validation.
- Identify the sampler, channel or accessor involved in an animation error. The examples print failures to standard error.
- Check each animation clock once per validation pass. Reject nonfinite base values hidden by sparse clock overrides.
- Group readers, editors, storage, assembly and validation by responsibility. Include nested modules in coverage reports.

## 0.12.0

Existing 0.11 calls keep their signatures. See [indexed reads](docs/STREAMS.md)
for examples and [benchmarks](docs/BENCHMARKS.md#version-012) for performance by CPU.

- Read selected integer rows or paired joint and weight streams into caller buffers with `gather_integers` and `gather_influences`.
- Check numbered skin pairs with `influence_set_count`. Missing partners, gaps and malformed suffixes return errors.
- Stream complete indexed or implicit faces with `triangles::Primitive::visit_triangles`. The caller supplies the vertex offset.
- Borrow aligned position blocks during visits. Reduce preflight and validation allocations and skip a redundant zero fill when expanding sparse accessors.
- Check packed byte and short indices while widening them. Read aligned 32-bit index blocks directly.
- Speed up `check_position_changes` for interleaved vertices with strides from 16 to 44 bytes. Every byte outside XYZ is still compared.
- Allow the compiler to inline GLB parsing in downstream release builds.
- Skip bounds work for unchanged packed position streams in multi-primitive meshes. Bitwise changes and nonfinite values are still checked.
- Reject inconsistent triangle counts while preserving explicitly empty legacy index streams.
- Report escaped custom attribute paths and identify the affected skin or texture field in edit and reference errors.
- Compare parsing and edits in separate release builds with `tools/edits.py`, including meshes split across 4,000 BIN runs.
- Compare version timings and heap usage with `tools/history.py --report`. The report includes both fresh and reused assembly.

## 0.11.0

- Reject an empty `buffers` array consistently across the full-document and geometry readers.
- Check both offsets for dense position alignment and refuse edits to extended position accessors.
- Report the failing accessor and component field when validating malformed sparse storage.
- Check, replace or write all skin sets for one mesh in a single transaction. Opt in to wider joint storage with `JointPolicy::Widen`.
- Read attributes in corner order with `Accessor::gather_floats`.
- Remap animated weights and cubic tangents with `remap_animated_morph_targets`. The existing remapper retains its rejection policy.
- Skip redundant bounds updates when appending position morphs with many zero rows.

## 0.10.0

- Check storage once per multi-primitive position edit or multi-set skin edit.
- Preflight a mesh with `Parsed::mesh_copy`. Borrow its binary views and copy shared accessors once.
- Append dense or sparse targets in a single transaction. Remap named morphs across meshes, including every node weight override. Unsupported animated slot changes fail before mutation.
- Visit accessor roles and count geometry once per referencing node. Applications choose their own import budgets.

Existing entry points remain available. Edit checks now reject malformed core references and duplicate existing target names. See [validation](docs/VALIDATION.md) and [mesh copying](docs/FINISHED.md#copy-a-mesh).

## 0.9.0

Inlay 0.9 adds reusable GLB output and checked mesh assembly. Existing 0.8 calls work
with both feature configurations. See the [assembly guide](docs/FINISHED.md) for examples.

- Check triangle indices in batches and preserve the first failing corner in errors.
- Stream position edits directly across segmented BIN data. Compare unchanged ranges without flattening either model or cloning whole JSON trees.
- Reject reversed byte ranges consistently on segmented and contiguous input.
- Finish an immutable [Glb](docs/FINISHED.md) with lazy JSON serialization, borrowed inspection and ownership transfer.
- Append mesh-local accessors and rebase references in one checked operation. Failed appends preserve the destination and mesh.

## 0.8.0

- Decode dense positions without a preliminary zero fill. Check packed floats and ordered u32 sparse indices in batches.
- Reuse validated accessor tables, inspect primitive and skin metadata, cap each accessor and stream paired rows or nonzero deltas.
- Read selected animation tracks with a shared allocation budget. Preserve cubic tangents and reject incomplete or excess output records.
- Build shared-clock animations and transfer builder tables into the finished document without cloning them.
- Update downstream `Channel` literals and exhaustive patterns for the new `sampler` field. See [migration and usage](docs/STREAMS.md).
- Compare builds without default features against pinned 0.6 and 0.7 trees with `python tools/history.py`.

## 0.7.0

- Transform fixed-size float rows in one checked batch. Reverse packed triangle indices and reject unsupported storage before returning output.
- Check document references and animation clocks. Visit positions, triangle indices and joint weights in bounded blocks.
- Write changed skin rows directly into a GLB and explicitly widen byte joint streams.
- Stream generated morph rows with signed-zero preservation or append sorted sparse rows with optional compact indices.
- Isolate gltf-rs in a separate comparison workspace. Native builds, tests and benchmarks use no gltf-rs.
- Assemble a GLB in an owned BIN vector with `glb::wrap_bin`. Reserving the file length up front avoids a second allocation.

## 0.6.0

- Edit packed and interleaved skin streams, reject narrowing overflow and append joints in batches while preserving implicit identity matrices. [Skin guide](docs/SKIN.md)
- Inspect triangle semantics, optional numbered attributes and implicit corner order. Reject malformed references. Unordered morph input needs an explicit compatibility call.
- Read a bounded JSON prefix without the binary payload and copy existing accessors with shared views.
- Preserve the 0.5 position API. Node inspection now rejects cycles. Both feature configurations expose the new APIs.

## 0.5.0

- Use `Limits` to cap input JSON, numeric results and validation work. Check `Accessor::try_moved` for explicit budget failures.
- Build with typed `Component` and `Dimensions` values. Invalid lengths, offsets, nonfinite fills, index layouts, sparse view strides and invalid rebases now fail before committing the edit.
- Inspect underlying I/O errors through `ReadError::Io` or `Error::source`. Update exhaustive matches and builder calls using the [migration guide](docs/VALIDATION.md#upgrading-from-04).
- Run [six small workflows](examples/workflows.rs) and independent comparisons with pinned Khronos GLBs and Blender. The `Parsed` position and morph interfaces are unchanged.

## 0.4.0

- Added optional `Editable` for JSON-only changes, borrowed `glb::Frame` output and batched interleaved writes.

## 0.3.0

- Introduced `GeometryReader`, checked differential benchmarks, coverage reporting and round-trip fuzzing.

## 0.2.0

- Added core validation, metadata, sparse morph editing and streaming output.

## 0.1.0

- Extracted shared GLB storage and checked position editing.
