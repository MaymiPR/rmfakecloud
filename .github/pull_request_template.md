## What and why

<!-- What changes for a user or for a reMarkable, and why. -->

## How it was checked

<!-- The local check, the tests added, and what ran on a device: the reMarkable's model and software version and what
     was done there. A change to what a reMarkable sees or loses needs a run on a device. -->

- [ ] `scripts/check.sh` passes
- [ ] A change to what the server does has a test; a change to the web ui has a step in `tests/e2e/ui.py`
- [ ] A user-facing change has its line in a new file in `changelog.d/` ([how](../changelog.d/README.md))
- [ ] Nothing private is in the change: no host name, address, token, device id or document of a real installation
