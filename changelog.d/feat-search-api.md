### New

- `GET /ui/api/find?q=&limit=` finds by name, for the signed-in person, their own tablets, their own documents and
  folders (not what is in the trash), their connections and, for an administrator, the mods in the package index this
  server keeps. The web ui's pages and actions are a list the page keeps itself.
  Only names are searched, never what a document holds, and nothing is fetched to answer. A query is at most 100
  characters, and at most 50 results come back. The documents' text search stays at `/ui/api/search`.
