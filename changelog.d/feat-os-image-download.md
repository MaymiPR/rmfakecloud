### New

- **OS versions** in a tablet's OS folder: reMarkable's images for the tablet's model, read from reMarkable's two
  hosts over https. **Install** is one press, as in reManager: the server downloads the image (at most 2 GB), checks
  it against the checksum reMarkable's list gives, sends it, and the tablet's own updater writes the slot that is not
  running, with the same checks and confirmations as an uploaded image.

### Improved

- An OS image is installed only when the tablet's updater names the key that checks its signature. Dispatcher 64:
  **Link again**.
