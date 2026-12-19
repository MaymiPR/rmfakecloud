### Fixed

- **OS install** and **Reboot** read the tablet's own battery, not the pen's, and run from 20% while the tablet
  charges (50% on battery). The OS tab shows the battery and whether it charges next to Install.
- A press made while the server reads the tablet waits for the read instead of failing, and a refusal says what
  holds the tablet ("a backup runs on this tablet now"). The OS tab reads the slots beside it and says what holds the
  tablet instead of asking again and again. A read of the slots that hangs lets go after 30 seconds (Check link
  after 60), with a line in the log.
- The link's SSH over Tailscale waits for Tailscale after a software update instead of failing every 15 seconds.

### Improved

- After a restart into the other slot on the same software, **Cloud** shows **Restarted into slot A** with one
  **Reconnect** button, at once after Reboot on the OS tab. Reconnect also re-enables Vellum's packages.
