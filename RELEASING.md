# Private releases

**Status — built · 2026-12-24.** Source tags and release notes for private Git consumers. Cargo registry publication stays disabled.

## Compatibility

The minimum supported Rust version for 0.5 is 1.95.0. Test the declared minimum on all CI platforms.
Announce any increase with migration instructions in a new minor release before 1.0.
Keep patch releases source-compatible. Record intentional breaks at minor boundaries.
Review the error variants, feature defaults and public dependency types together with method signatures.

The Git package stays `inlay` so existing dependency keys work. The unrelated registry package already
uses that name. If registry distribution is reconsidered, recheck `inlay-glb` and preserve the Rust
library target name `inlay`. No registry name is reserved. The [license record](docs/PROVENANCE.md)
continues to apply. Keep GPL-3.0-or-later unless an appropriate rights review supports a change.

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
