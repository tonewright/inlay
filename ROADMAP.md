# Roadmap

**Planned work after 0.12 · 2026-12-29.** See the [changelog](CHANGELOG.md) for shipped APIs.

## Library

- Track the [paired benchmarks](docs/BENCHMARKS.md#version-012) across releases. Repeat timing outliers on an idle host before setting thresholds.
- Check whether updating thousands of accessor bounds can use less memory without changing untouched JSON or BIN bytes.
- Test the [1.0 compatibility risks](RELEASING.md#before-committing-to-10) in small downstream crates before changing construction or ownership.

## Distribution

- Obtain clearance for historical material and source credits in the [visibility review](RELEASING.md#before-a-visibility-change).
- At [launch](RELEASING.md#at-public-launch), enable private reporting and verify the external contribution workflow. Registry publication remains disabled.
