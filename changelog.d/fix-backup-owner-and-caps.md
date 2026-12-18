### Fixed

- A tablet's backups are the account's that made or loaded them: another account, even with a tablet paired under
  the same device id, does not see, download, put back or delete them. After a reset, a backup of the tablet before
  is listed with a note and put back after a second confirmation.
- **Load a backup**, a file sent to the tablet and an OS image stop when the server's disk falls below its floor of
  free space, and a loaded backup is at most 64 GB.
