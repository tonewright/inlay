# Inlay roadmap

**Status — partly built · 2026-12-25.** The 0.9 candidate supports segmented edits, immutable output and checked mesh assembly. Distribution remains private through Git.

## Before opening the repository

- Complete the [visibility review](RELEASING.md#before-a-visibility-change) including existing repository history and a working private reporting route.
- Test the release revision from a clean checkout and keep the Rustdoc archive, package checks and reproducible benchmark instructions together.
- Verify API compatibility against the 0.8 consumer baseline with both feature settings. Coordinate changes to the baseline with downstream builds.

## After 0.9

- Measure larger segmented documents and many-primitive meshes on dedicated hardware. Investigate sustained slowdowns with representative models.
- Evaluate a checked mesh-copy helper once extension ownership and legacy sparse copy behavior are specified. Preserve untouched views and custom attributes.
- Collect downstream feedback before promising a stable 1.0 API. Keep application-specific import budgets and authoring policy in [consumers](docs/BOUNDARIES.md).
