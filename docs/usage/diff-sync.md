# Sync 1.0 and sync 1.5

reMarkable software 2.10 brought a second way to sync, sync 1.5: only the parts of a document that changed travel,
and edits made on two devices at once are told apart. New accounts use it; the web ui's archive and sharing need it.

An account still on sync 1.0 switches with the command line (keep `-a` if it is an administrator, see
[CONFIGURATION.md](../CONFIGURATION.md#accounts-from-the-command-line)):

```sh
docker exec rmfakecloud /rmfakecloud-docker setuser -u NAME -a -s
```

Pair the reMarkable again afterwards; it then uploads everything. The sync 1.0 files stay where they were.
`-s=false` switches back.

## How sync 1.5 keeps files

Everything is in the account's `sync/` folder, each file named by the SHA-256 of its content:

- **Pieces of documents:** pages, a document's settings and metadata, the cached text of converted handwriting.
- **Indexes:** each document has an index naming its pieces; the root index names every document's index. Folders
  are documents too, and which folder a document is in is part of its metadata, not of the indexes.
- **`root`:** the name of the current root index.
- **`.root.history`:** every earlier root, one line per generation with its date. A change on any device makes a new
  root and a new generation; a device that sends a change based on an old generation is told to sync first.

## Getting lost documents back

Earlier roots stay in the folder, so a document that dropped out of the tree can be put back. Two tools of the
original Go server do it; they are in this repository's Go sources and read the same data folder. Build them with
[Go](https://go.dev/doc/install):

```sh
go build -o history2git15 ./cmd/history2git15
go build -o relinkfile15 ./cmd/relinkfile15
```

> **Warning:** stop the server before either tool runs. A reMarkable syncing while `relinkfile15` works can corrupt
> the account.

`history2git15` turns the history into a git repository, one commit per generation, in a `history` folder beside the
file. `-tail 20` keeps only the last 20 generations.

```sh
./history2git15 -tail 20 data/users/NAME/sync/.root.history
```

In each commit, `doctree` lists the folders and documents with their last change, and `tree` holds every document's
metadata as JSON. Find the generation that still had the document and note its root hash (the commit's subject).

`relinkfile15` puts documents back into the current tree as they were in that root. It reads the data folder from
`DATADIR`, as the server does, and takes the documents' names as `doctree` shows them:

```sh
DATADIR=./data ./relinkfile15 -user NAME -root-hash ROOT_HASH "Notebook 42" "My calendar.pdf"
```

It matches names only, not folders, and the document's folder must still exist.
