# Security

rmfakecloud-rs holds people's notes and documents, the passwords of their accounts (as hashes), and the key that signs
every login and paired reMarkable. A way to read, change or remove another account's documents, to sign in or act as
another account, to reach a file outside the data folder, or to make the server run something from the content of a
document, is a security bug.

Please report one privately with GitHub's **Report a vulnerability** button (Security tab > Advisories), not in a
public issue. Include the version or commit, how the server is run, and the steps that trigger it. Leave out your
own host names, addresses, tokens and documents.

Fixes go into `main` and the next release; only the newest image is supported. A release's image has the release's
tag, for example `v1.2.0`.

After a report: an answer within 7 days, and a fix or a plan within 30. A fix is released before its details are
made public; the advisory then names the fixed version and credits the reporter, if they want that. How a fix is
made is in [CONTRIBUTING.md](CONTRIBUTING.md#security-fixes).

The image is `ghcr.io/maymipr/rmfakecloud-rs`, and each published image carries a GitHub build provenance attestation:
`gh attestation verify oci://ghcr.io/maymipr/rmfakecloud-rs:latest --repo MaymiPR/rmfakecloud-rs`. No other image and no
other download location is the project's.

`.env` (with `JWT_SECRET_KEY` and any passwords) and the data folder are secrets: keep both readable by their owner
only, and never attach either to an issue.
