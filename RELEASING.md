# Private releases

**Release policy · 2026-12-26.** This workflow creates a private Git tag and release notes. Cargo registry publication stays disabled.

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

Opening this repository and publishing a package are separate decisions. Keep `publish = false` and the private release workflow guard. No CI job changes visibility.

1. Review every reachable branch, tag and commit, including contributor identities, provenance references, project names and historical model labels. Check rights to redistribute the source and retained notices. Removing text at the tip leaves earlier revisions intact.
2. Review release notes, attachments, pull requests, comments, CI logs, artifacts and repository settings for material that must stay private. Check private build dependencies and fork permissions. Resolve any exposure before opening the repository.
3. Establish private reporting channels for outside contributors and test them from a separate account. Update [security reporting](SECURITY.md) and [conduct reporting](CODE_OF_CONDUCT.md) with the verified routes.
4. Verify a fresh clone on a machine with access to this repository alone. Run [verification](CONTRIBUTING.md#verification), inspect the package and open the Rustdoc artifact at `inlay/index.html`. Use a full clone for version comparisons.
5. Obtain explicit owner authorization for visibility. Verify branch rules, reporting routes, links and external read access after the change. Review any future public release automation independently.

## Cut a verified version

1. Set the manifest version and refresh the root, fuzz and comparison lockfiles. Start the new entry in [CHANGELOG.md](CHANGELOG.md)
   with a level-two heading containing only the version. Keep its links relative to the repository.
2. Run [verification](CONTRIBUTING.md#verification) and `python tools/package.py` from a clean checkout.
   Check the output archive, local links and tests in both configurations. Archive contents stay private.
3. Compare the public API with the baseline in [CI](.github/workflows/check.yml) using cargo-semver-checks
   0.52.0. Run with `--release-type minor` for compatibility checks even across 0.x releases. Review
   intentional breaks, add migration notes and verify real consumers before advancing that baseline.
   For a new line, pin the first reviewed implementation commit, then pin the actual release on
   subsequent development. Also compile downstream consumers because API checks have limited coverage.
4. Push the reviewed commits to main. Check that the exact commit passes every job in **Check Inlay**.
5. In **Actions**, choose **Private GitHub release**, select **Run workflow** on main and enter the
   package version without the leading v. The workflow rechecks privacy, the tip of main, the green
   push, the changelog and the package. Its write job creates the private Git tag and release notes.
6. Verify the release target and notes. Give consumers the full revision and upgrade guidance.
   Roll back by restoring their previous manifest and lockfile. Use a new version for corrections.

No workflow runs `cargo publish`. The docs.rs configuration describes an eventual documentation build.
Use `cargo doc --locked --no-deps --all-features` locally while the source stays private.
