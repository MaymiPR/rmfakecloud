### Fixed

- **Unpair** on the Devices page now unpairs for good: the tablet's user tokens stop working with its device token,
  so its next sync is refused and can no longer add the device back. A sync never adds a device; only pairing does.
  The row leaves the list at once, and a failure stays on the row.
- Unpair tells a tablet linked here, so it shows itself as not paired: dispatcher 65 takes its device and user
  tokens out of xochitl.conf, a copy kept first, and restarts the interface. **Link again** to get it. Any other
  tablet shows as disconnected at its next sync. The link and the backups stay.
