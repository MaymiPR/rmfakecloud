### Improved

- On a tablet's Mods tab, an update or a removal on a tablet that is asleep or away now opens its dialog from the
  tablet's last read, says so, and offers "Run when it is back" for exactly the mods that list names. The server reads
  the tablet again before it runs. An install, and a removal that another installed mod needs, still need the tablet
  to answer.
- A package action waiting on the server's queue runs only when a fresh plan from the tablet changes no package
  beyond those its dialog showed; otherwise it ends with "the tablet changed since this was asked: ask again".
