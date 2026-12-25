# Project boundaries

**Status — built · 2026-12-24.** Inlay owns portable GLB storage. Consumers can adopt it independently.

| Operation | Owner |
| --- | --- |
| Header, JSON, BIN, padding, segmented buffers | Inlay · `glb`, `parsed`, `editable`, `chunk` |
| Append mesh parts, cache output JSON and lend segmented models | Inlay · [finished models](FINISHED.md) |
| Construct views, accessors, skin streams and morphs | Inlay · `bin` |
| Index read-only geometry and resolve shared storage ranges | Inlay · `reader`, `layout` |
| Decode attributes and read existing vertex identifiers | Inlay · `accessor`, `parsed` |
| Inspect triangle attributes, edit weights and append joints | Inlay · [skin and triangle guide](SKIN.md) |
| Check shared storage, apply positions and compare edits | Inlay · `positions` |
| Validate core references, scene hierarchy, palettes and topology | Inlay · `validate`, `scene`, `geometry`, `references` |
| Check animation channels, transform stored rows and reverse dense triangles | Inlay · `animation`, `rows` |
| Resolve selected tracks, build clips, finish storage tables and reuse decoded layouts | Inlay · [stream guide](STREAMS.md) |
| Inspect names, append sparse position morphs and stream edits | Inlay · `metadata`, `morph`, `parsed`, `positions` |
| Weight-sum tolerance, allowed influence count and mesh layout | Each consumer |
| Fit identity, exact source digest, permitted meshes, correction stacks, portable shapes and replay math | Cadenza and its separate `mesh-edit` crate |
| Scene naming, game attribute meanings, vertex mapping, coordinate conversion, Blender and native export | Overtone |
| Opening files, permissions, staging, publishing and rollback | Each caller |

## Dependency direction

Both consumers can pin the same Inlay revision. Inlay builds without either checkout. Keep replay math independent of GLB.
A standalone crate inside Cadenza would work for position edits alone. A separate repository lets format changes and
fixture tests ship independently of authoring and runtime features.

## Adoption

1. Keep the existing consumer's selection rules. Cadenza requires a unique mesh and one instance with a single packed
   triangle primitive. Overtone can resolve a node name and gather several primitives.
2. Run old and new paths on the same fixtures. Compare vertex order, positions, custom lanes, rejected edits, bounds
   and serialized output. Review regenerated model hashes separately.
3. Switch one caller at a time and remove the replaced implementation in the same change. Keep host checks and their tests.
4. Verify package licenses and private repository access in each build. Revert manifest and lockfile together if needed.

## What ships

The Cargo package contains source, examples, tests, benchmarks, Cargo metadata, the README, changelog, license,
subject documentation and native tests. Comparison tooling lives in a separate workspace. Local fixtures,
captures, host adapters and credentials stay outside the package. Registry publishing is disabled.
