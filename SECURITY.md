# Reporting a security issue

**Security policy · 2026-12-26.** This policy covers the latest Git release and `main`.

Use the repository’s **Report a vulnerability** option when available. While the repository is private,
send a private report to a Tonewright repository administrator through your existing team contact.
If the report involves that administrator, contact a different organization owner. Keep sensitive
details out of the issue tracker, pull requests, CI logs and benchmark submissions.

Include the affected revision, platform, feature flags, observed effect and a minimal synthetic
reproduction if available. Remove private models, credentials, personal paths and customer data.
Maintainers confirm the affected scope, coordinate a fix and regression test, and notify affected
consumers privately before sharing a public description. No response deadline is guaranteed.

For files supplied by other people, cap input sizes, use [reader limits](docs/VALIDATION.md#handling-large-inputs)
and isolate workloads where appropriate. Geometry validation covers only the documented subset.
Discard partial writes after errors and verify the destination before replacing a source file.
