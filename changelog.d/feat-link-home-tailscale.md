### New

- **Link a tablet** offers three ways side by side: **Home network** and **USB** with the root password, sent once
  and only from a server on the tablet's own network to a device that offers root a password login, and
  **Tailscale** with no password. The command stays under **Other ways**. First links are limited to a few a minute.
  A tablet that answers with another host key says **Host key changed** and offers **Forget this tablet**.

### Fixed

- **Connect** in the link dialog no longer unlinks a tablet linked before: it keeps its link and changes only its
  address, and only when the pinned host key answers there.
