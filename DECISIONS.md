# Documentation index

**Inlay 0.12 · 2026-12-29.** Start with the [README](README.md) for installation and a position edit. Run `cargo doc --locked --no-deps --open` for the API reference.

## Using Inlay

| Question | Reference |
| --- | --- |
| Which layouts can I read and which bytes can change? | [Format and fidelity](docs/FORMAT.md) |
| What does my application need to check? | [Library scope](docs/BOUNDARIES.md) |
| How do I choose a reader, validate a model and set limits? | [Validation](docs/VALIDATION.md) |
| How do I inspect triangles and edit joint weights? | [Skinning](docs/SKIN.md) |
| How do I gather selected rows and stream triangles? | [Indexed reads](docs/STREAMS.md#gather-triangle-corners) |
| How do I read geometry in blocks or load selected tracks? | [Streaming](docs/STREAMS.md) |
| How do I reorder or remove morphs? | [Target slots and weights](docs/VALIDATION.md#remap-named-targets) |
| How do I combine meshes and reuse a finished model? | [Assembly](docs/FINISHED.md) |
| How do I verify output with another reader? | [Round trips](docs/ROUNDTRIP.md) |
| Where does Inlay allocate? | [Memory and measurement](docs/PERFORMANCE.md) |
| How do versions compare? | [Benchmark results](docs/BENCHMARKS.md) |

## Maintaining Inlay

- [Module responsibilities](docs/BOUNDARIES.md#code-organization)
- [Contribution and verification](CONTRIBUTING.md)
- [Dependency choices](docs/DEPENDENCIES.md) and [source credits](docs/PROVENANCE.md)
- [API stability review](RELEASING.md#api-review-for-012) and [release checks](RELEASING.md)
- [Changelog](CHANGELOG.md) and [roadmap](ROADMAP.md)
