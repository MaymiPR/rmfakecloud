### New

- **Keep awake** in **Tools** on the tablet's page keeps a tablet from going to sleep, per tablet. While it is on, the
  server holds one connection to the tablet, over the home network, USB or Tailscale as the link reaches it, and
  every 20 seconds brings the pen into range and out again (dispatcher 71), which writes no file; while the pen is in
  use it sends nothing, so no stroke is cut. The tablet then shows no sleep screen and asks for no passcode. A dropped
  connection is opened again by itself, waiting longer after each failure. Off stops it at once and leaves nothing
  on the tablet. The switch's line says when the tablet is not awake now, and why.
