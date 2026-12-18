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
- **Home network** trusts the home network and the owner's eye for the one first link. The server checks the address
  (private, and on `RM_HOME_NETWORKS` or a network it reaches directly) and looks at the device (a Dropbear
  greeting, a password login offered to root). Those checks turn away an address on another network and a computer,
  printer or phone typed by mistake. They do not stop a router or another device that runs Dropbear with password
  logins, nor a device made to answer like a reMarkable, so the owner must confirm the host key's fingerprint
  (**This is my tablet**) before the password field opens, and the server sends the password only to that key. The
  fingerprint is only a check when it is compared where the home network cannot reach: on the owner's own computer
  cabled to the tablet by USB, as **How to compare** on the page says, where the same tablet shows the same one. A device in the tablet's place that the owner confirms without comparing receives the
  root password, and its key is pinned. A server in a container without `RM_HOME_NETWORKS` cannot tell the home
  network and takes any private address; the page says so. After the first link a changed host key is refused.
  Where that risk matters, use USB or the command, and change the root password if in doubt.

First links are limited to 5 a minute for each account, each address as typed and each address a name is looked up
to, and only port 22 is tried. Every Connect answers after one fixed wait, a tablet found or not, and one that finds
no tablet gives one answer whatever the reason. Off the home network a Connect connects to nothing and no host key is
read, kept or shown: the command's secret proves the tablet, and only then is the key it answered with pinned. Until
then the tablet is connected to only when the owner chooses **Check link**, never by the page's own reads; each such
Check counts against the same tries, answers after the same fixed wait and gives one answer whatever went wrong, and
a wrong secret pins nothing and forgets the secret, after which nothing is connected to until a new Connect. The
page shows a key's fingerprint only at a Connect where the password may go, and once a tablet is linked. A tablet not
linked yet keeps the key its first Connect on the home network saw for 10 minutes, a later Connect off the home
network included. Over Tailscale, the node must show a reMarkable's model, xochitl and root's
home before anything is written, and a `100.64.0.0/10` address is taken only from a server on a tailnet itself or by
its MagicDNS name.
