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

## The first link of a tablet

The tablet link puts this server's key on a reMarkable once, then uses only that key and the tablet's pinned host
key ([tablet-link.md](docs/remarkable/tablet-link.md#link-a-tablet)). The first link is the moment a mistake costs
the most, so this is what each way trusts:

- **USB** trusts the cable: the password goes only when the server's own end of the connection is in the USB network.
- **Other ways** (the command) trusts nothing on the network: the tablet must give back a one-time code that only the
  command left on it.
- **Tailscale** trusts the tailnet: the address belongs to the node Tailscale says it does, and Tailscale SSH lets
  this server in by the tailnet's own rules. No password is sent. The link's own port is reached on that same address
  and its host key pinned. Whoever runs the tailnet can change who answers.
- **Home network** trusts the home network for the one first link. The server checks the address and looks at the
  device before it sends the password, and those checks stop a mistake (a router, a computer, an address on another
  network). They do not stop a device already on the home network that is made to answer like a reMarkable (Dropbear,
  a password login) in the tablet's place, or that takes over the tablet's address during that one link: it would
  receive the root password, and the server would pin its key. After the first link a changed host key is refused.
  The fingerprint under **Manage** is the check afterwards: it must match the one `ssh` shows on a computer cabled to
  the tablet. Where that risk matters, use USB or the command, and change the root password if in doubt.

First links are limited to 5 a minute for each account and each address, and only port 22 is tried.
