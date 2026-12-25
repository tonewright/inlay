# Inlay decisions

**Status — built · 2026-12-24.** Read the relevant contract before changing shared behavior.

- [Boundaries](docs/BOUNDARIES.md) assigns format, authoring and runtime responsibilities and outlines consumer adoption.
- [Skin edits](docs/SKIN.md) covers palette extension, joint storage widths, triangle inspection and header-only reads.
- [Format](docs/FORMAT.md) defines supported inputs, vertex identity, alias rejection and byte preservation.
- [Finished models](docs/FINISHED.md) covers transactional append, cached output and segmented position edits.
- [Streams](docs/STREAMS.md) covers reusable geometry validation, bounded morph and attribute reads, animation tracks and builder finalization.
- [Validation](docs/VALIDATION.md) describes reference checks, row edits, animation support, the reader levels, editing workflow and resource limits and builder migration.
- [Benchmark record](docs/BENCHMARKS.md) records versioned comparisons with gltf-rs, a mesh name comparison with ugltf, streaming costs and peak heap.
- [Performance](docs/PERFORMANCE.md) explains allocations, benchmark methodology and measured results.
- [Dependencies](docs/DEPENDENCIES.md) records dependency choices and verification.
- [Provenance](docs/PROVENANCE.md) identifies source revisions, adapted files and licenses.
- [Round trip](docs/ROUNDTRIP.md) records synthetic comparisons with both consumers.
- [Changelog](CHANGELOG.md) covers consumer-visible changes in each version.
- [Releasing](RELEASING.md) defines private Git releases, compatibility and minimum toolchain policy.
- [Roadmap](ROADMAP.md) tracks adoption and remaining work.
