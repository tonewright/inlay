# GitHub releases

**Release policy · 2026-12-26.** Preview the notes for a verified commit on `main`. Creating a release requires a separate manual choice. No workflow changes visibility or publishes to a registry.

## Compatibility

The minimum supported Rust version for 0.9 is 1.95.0. Test the declared minimum on all CI platforms.
Announce any increase with migration instructions in a new minor release before 1.0.
Keep patch releases source-compatible. Record intentional breaks at minor boundaries.
Review the error variants, feature defaults and public dependency types together with method signatures.

The Git package stays `inlay` so existing dependency keys work. The unrelated registry package already
uses that name. If registry distribution is reconsidered, recheck `inlay-glb` and preserve the Rust
library target name `inlay`. No registry name is reserved. The [license record](docs/PROVENANCE.md)
continues to apply. Keep GPL-3.0-or-later unless an appropriate rights review supports a change.

## Before a visibility change

1. Review every reachable branch, tag and commit, including contributor identities, upstream references, project names and historical model labels. Confirm rights to redistribute the source and retained notices. A clean tip leaves earlier revisions intact.
2. Review release notes, attachments, pull requests, comments, CI logs and artifacts. [GitHub makes Actions history and logs public](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/managing-repository-settings/setting-repository-visibility) when visibility changes.
3. Check that the README revision, API baseline and [history comparisons](tools/history.py) resolve in a fresh clone. If history changes, update the affected references and rerun verification.
4. Verify the default branch ruleset, required checks and [code owners](.github/CODEOWNERS). Confirm GitHub Actions has read-only defaults. Review fork approvals and the actions permitted to run on contributions.
5. Check the [contact request](.github/ISSUE_TEMPLATE/contact.md) and agree on a private response channel. Never ask a reporter to put sensitive details in an issue.
6. Obtain explicit owner authorization before changing visibility. Keep Cargo publishing disabled.

### At public launch

1. Enable GitHub private vulnerability reporting in repository settings. Check the [security policy](SECURITY.md) from an outside account and verify that **Report a vulnerability** opens the private form.
2. Check the [conduct policy](CODE_OF_CONDUCT.md) and contact template from that account. Confirm that a reporter can request contact without describing the incident.
3. Recheck branch rules, fork workflow approvals, badges and clone access. Run [verification](CONTRIBUTING.md#verification) from a checkout without private repository access.

## Prepare a version

1. Set the manifest version and refresh the root, fuzz and comparison lockfiles. Start a [changelog](CHANGELOG.md) entry with a level-two heading containing only the version.
2. Run `python tools/release.py` from the repository root to preview the current version. Check the linked guides and describe any migration steps.
3. Run [verification](CONTRIBUTING.md#verification) from a clean checkout. Inspect the package, local links and tests with both feature settings.
4. Compare both public APIs against the [CI baseline](.github/workflows/check.yml) with cargo-semver-checks 0.52.0 and `--release-type minor`. Test downstream builds before advancing the baseline. Record intentional breaks and pin the release revision for subsequent development.
5. Merge the reviewed PR. Wait for **Check Inlay** to pass on that exact push to `main`.

## Run the workflow

1. In **Actions**, select **Prepare GitHub release** and **Run workflow** on `main`.
2. Enter the stable package version without the leading `v`. Keep `preview` selected and review the job summary.
3. When authorized, run the workflow again with the matching mode below.

| Mode | Repository | Result |
| --- | --- | --- |
| `preview` | Either | Verifies the package and renders notes. No write job runs. |
| `private` | Private | Creates a private GitHub release and tag at the checked commit. |
| `public-draft` | Public | Creates an unpublished draft. Review its target and notes before separately authorizing publication. |

The write job rechecks visibility and the tip of `main`. Existing tags, releases or drafts for
the same version stop the job. Inspect an existing draft before taking further action.
For a completed release, verify the target and share the full revision and upgrade guidance.
Use a new version for corrections. To roll back a dependency, restore its manifest and lockfile together.
