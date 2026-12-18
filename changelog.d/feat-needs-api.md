### New

- `GET /ui/api/needs` lists what waits for the signed-in person, each with the one action that fixes it: a passcode
  reset asked on one of their tablets, the notes their Obsidian sync holds for a choice and the removals that wait for
  their OK, and for an administrator their own linked tablets' needs (a software update that removed the link, an
  extra whose key or address changed, a backup that failed, another device at a tablet's address) and a newer server
  version. It reads only what the server holds and asks no tablet, so the new pages can show it as often as they like.
