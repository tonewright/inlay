# Report a security issue

**Current policy · 2026-12-26.** This policy covers the latest Git release and `main`.

## Report privately

1. Open [Security](https://github.com/tonewright/inlay/security) and choose **Report a vulnerability** if available.
2. Follow [GitHub’s private reporting instructions](https://docs.github.com/en/code-security/how-tos/report-and-fix-vulnerabilities/report-privately). Include the revision, platform, feature flags, impact and a minimal synthetic example.
3. Remove credentials, private models, personal paths and customer data before sending the report.

If the button is missing, use an existing private maintainer contact. You can also
[request a private contact](https://github.com/tonewright/inlay/issues/new?template=issue.yml&title=Private%20contact%20request).
The request and your username are visible to everyone who can read the repository.
Wait for a maintainer to offer a private channel before sharing details.
In the issue form, choose **Other** and write only “Please provide a private way to contact a maintainer.”

Keep sensitive information out of public issues, pull requests, CI logs and benchmark submissions.
Maintainers assess the impact, coordinate a fix and regression test, and notify affected users
privately before public disclosure. There is no guaranteed response time.

## Handle untrusted files

Cap input sizes, set [reader limits](docs/VALIDATION.md#handling-large-inputs) and isolate workloads
where appropriate. Geometry validation covers only the documented subset. Discard partial writes
after errors and verify the destination before replacing a source file.
