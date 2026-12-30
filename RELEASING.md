# GitHub releases

**Release policy · 2026-12-29.** Preview the notes for a verified commit on `main`. Creating a release requires a separate manual choice. No workflow changes visibility or publishes to a registry.

## Compatibility

The minimum supported Rust version for 0.12 is 1.95.0. Test the declared minimum on all CI platforms.
Announce any increase with migration instructions in a new minor release before 1.0.
Keep patch releases source-compatible. Record intentional breaks at minor boundaries.
Review the error variants, feature defaults and public dependency types together with method signatures.

The Git package stays `inlay` so existing dependency keys work. The unrelated registry package already
uses that name. If registry distribution is reconsidered, recheck `inlay-glb` and preserve the Rust
library target name `inlay`. No registry name is reserved. The [license record](docs/PROVENANCE.md)
continues to apply. Keep GPL-3.0-or-later unless an appropriate rights review supports a change.

### API review for 0.12

Compared with 0.11, 0.12 adds six functions and methods. No existing public function
signature changed. The default `editable` feature, dependency versions and minimum Rust
version are unchanged. For 0.12.1, CI checks both feature configurations against 0.12.0 with patch compatibility rules.

| Addition | Caller responsibility |
| --- | --- |
| `Accessor::gather_integers` and `gather_influences` | Provide equally sized selections and output slices. Check palette membership separately. |
| `influence_set_count` on an attribute map, a triangle primitive or a checked primitive | Choose how many complete pairs the application supports. |
| `triangles::Primitive::visit_triangles` | Choose the vertex offset and discard partial output on error. |

The [migration examples](docs/STREAMS.md) cover repeated selections and rebased triangles.
Use `ReadError` variants for control flow. Diagnostic text and the precision of a field
path can change as checks become more specific.

### Before committing to 1.0

| Compatibility risk | What to verify |
| --- | --- |
| Callers construct `Limits` and `InfluenceSet` with struct literals. | Adding fields breaks those literals. Provide a construction path before adding a field or restricting construction. Include a const use of `Limits` in migration tests. |
| Callers match `AccessorRole`, `Component` and `Dimensions` exhaustively. | Decide which sets are closed. For an extensible set, introduce a fallback match in examples before requiring one. |
| Triangle descriptors expose counts and owned accessors. | Check both borrowed reads and moving out an accessor before making fields private. A getter alone cannot replace a move. |
| JSON values cross the API boundary. | Test callers using `serde_json::Value` and the optional `editable` re-exports before upgrading either JSON dependency. |
| Signatures alone cannot express fidelity. | Keep fixtures for byte-identical no-ops, signed zero, selected rows, explicit legacy reads and failure before output. |

## Before a visibility change

1. Review every reachable branch, tag and commit, including contributor identities, upstream references, project names and historical model labels. Confirm rights to redistribute the source and retained notices. A clean tip leaves earlier revisions intact.
2. Review release notes, attachments, pull requests, comments, CI logs and artifacts. [GitHub makes Actions history and logs public](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/managing-repository-settings/setting-repository-visibility) when visibility changes.
3. Check that the README revision, API baseline and [history comparisons](tools/history.py) resolve in a fresh clone. If history changes, update the affected references and rerun verification.
4. Verify the default branch ruleset, required checks and [code owners](.github/CODEOWNERS). Confirm GitHub Actions has read-only defaults. Review fork approvals and the actions permitted to run on contributions.
5. Check the [contact request](https://github.com/tonewright/.github/issues/new?template=issue.yml&title=Private%20contact%20request) and agree on a private response channel. Never ask a reporter to put sensitive details in an issue.
6. Obtain explicit owner authorization before changing visibility. Keep Cargo publishing disabled.

### At public launch

1. Enable GitHub private vulnerability reporting in repository settings. Check the [security policy](SECURITY.md) from an outside account and verify that **Report a vulnerability** opens the private form.
2. Check the [conduct policy](https://github.com/tonewright/.github/blob/main/CODE_OF_CONDUCT.md) and the linked private contact request from that account. Confirm that a reporter can request contact without describing the incident.
3. Recheck branch rules, fork workflow approvals, badges and clone access. Run [verification](CONTRIBUTING.md#verification) from a checkout without private repository access.

## Prepare a version

1. Set the manifest version and refresh the root, fuzz and comparison lockfiles. Start a [changelog](CHANGELOG.md) entry with a level-two heading containing only the version.
2. Run `python tools/release.py` from the repository root to preview the current version. Check the linked guides and describe any migration steps.
3. Run [verification](CONTRIBUTING.md#verification) from a clean checkout. Inspect the package, local links and tests with both feature settings.
4. Compare both public APIs against the [CI baseline](.github/workflows/check.yml) with cargo-semver-checks 0.52.0 and `--release-type minor`. Test downstream builds before advancing the baseline. Record intentional breaks and pin the release revision for subsequent development.
5. Merge the reviewed PR. Wait for **Check Inlay** to pass on that exact push to `main`.

## Run the workflow

1. In **Actions**, select **Prepare GitHub release** and **Run workflow** on `main`.
2. Enter the stable package version without the leading `v`. Keep `preview` selected. Review the notes in the job summary and download the `inlay-release-assets-<attempt>` artifact.
3. When authorized, run the workflow again with the matching mode below.

| Mode | Repository | Result |
| --- | --- | --- |
| `preview` | Either | Builds and tests the assets and renders notes. No write job runs. |
| `private` | Private | Creates a private release with all three assets and a tag at the checked commit. |
| `public-draft` | Public | Attaches the assets to an unpublished draft. Review its target and notes before separately authorizing publication. |

The write job rechecks visibility and the tip of `main`. Existing tags, releases or drafts for
the same version stop the job. Inspect an existing draft before taking further action.
For a completed release, verify the target and share the full revision and upgrade guidance.
Use a new version for corrections. To roll back a dependency, restore its manifest and lockfile together.

## Release assets

Each **Prepare GitHub release** run builds a fresh bundle. The write job downloads that run’s
artifact by ID and verifies the manifest, both payloads and the documentation revision.
ZIP timestamps can differ between runs. Always use the checksums attached to the same release. **Check Inlay** also builds the same
bundle for pull requests. A PR preview can refer to GitHub’s temporary merge commit.

| Download | Contents |
| --- | --- |
| `inlay-<version>.crate` | Cargo source package tested with both feature settings. Extract it as a gzip-compressed tar archive. |
| `inlay-<version>-rustdoc.zip` | All-feature API reference built from the unpacked package, plus the license and Git revision. Open `inlay/index.html` after extraction. |
| `SHA256SUMS` | SHA-256 digests of the two downloads. Run `sha256sum --check SHA256SUMS` in the same directory as the files. |

To reproduce the bundle locally, run `python tools/package.py --assets` from a clean checkout.
The files appear in `target/release-assets/` by default.
Use a fresh target directory when changing versions. No registry upload is involved.

If an upload fails, inspect the draft and its attachments before retrying. Do not publish a
partial draft. Confirm the Git revision and verify both downloaded files against the manifest.
