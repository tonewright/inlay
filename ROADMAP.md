# Roadmap

**Planned work after 0.9 · 2026-12-26.** See the [changelog](CHANGELOG.md) for shipped APIs.

## Library

- Measure segmented files with many primitives on dedicated hardware. Track elapsed time and peak allocations separately.
- Define how a mesh copy should handle extensions and unordered sparse data before adding a convenience API. A copy must preserve untouched views and custom attributes.
- Collect examples of incompatible API changes and migration costs before committing to a stable 1.0 API.

## Distribution

- Obtain clearance for historical material and source credits in the [visibility review](RELEASING.md#before-a-visibility-change).
- At [launch](RELEASING.md#at-public-launch), enable private reporting and verify the external contribution workflow. Registry publication remains disabled.
