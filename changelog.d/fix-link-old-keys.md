### New

- **Manage** says when the tablet holds link keys this server does not know, with **Remove** to take them off. Other
  keys stay. The dispatcher is version 75: link the tablet again to get it.

### Fixed

- **Add a tablet** for a tablet linked before: once it pairs, the old link's key line comes off the tablet at the next
  check, by its tag; before, each new link left one more `rmfakecloud-link-` line in `authorized_keys`.
