### New

- The server checks a tablet's health in one read-only pass (`POST /ui/api/tablets/<device>/health`): the link
  software, the cloud connection, each extra, the interface and the mods. Each problem says why in plain words and
  names the one action that fixes it; nothing runs by itself.
