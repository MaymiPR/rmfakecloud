# rmfakecloud in Rust: status and hand-off

This branch (`rust-rewrite`) replaces the Go server with a Rust one. The web ui (`ui/`, React) is unchanged
and is embedded into the binary. The Go sources are still in the tree as the reference the Rust server is
tested against; they can be deleted once you no longer want the parity run.

**Where it stands:** the server is rewritten, the upstream fixes are ported, a Paper Pro Move on
3.29.1.0 pairs and syncs with it, and the feature phase described under "Features added" is done.
Not started: rMObsidian and rMPaprika integration.

**Tested on a real tablet (rewrite phase):** pairing, notebook sync both ways, upload, delete, unpair and
pair again, handwriting conversion. **Not yet tested on a tablet:** everything in "Features added".
Run the checklist at the end on a copy of your data directory.

## Behind an HTTPS proxy (Caddy, nginx ...)

Set `RM_HTTPS_COOKIE=1` so the sign-in cookie is only ever sent over https. In a compose file:

```yaml
    environment:
      - RM_HTTPS_COOKIE=1
```

Without it the server warns at start: `RM_HTTPS_COOKIE is not set, use only when not using https!`

## Build and run

```sh
(cd ui && pnpm install && pnpm build)   # the ui is embedded at compile time; skip it for an api-only binary
cargo build --release
JWT_SECRET_KEY=… STORAGE_URL=https://your.host DATADIR=/path/to/data target/release/rmfakecloud
target/release/rmfakecloud setuser -u me -p secret -a
target/release/rmfakecloud --help       # every environment variable
```

Environment variables, the data directory layout, token formats and the command line are the Go server's.
An existing `DATADIR` and paired devices keep working (same `JWT_SECRET_KEY`); the parity run checks that
each server reads the directory the other one wrote.

`Dockerfile` builds the Rust server (the Go one is kept as `Dockerfile.go`). It was written but **not built
here** (no Docker daemon in the workspace).

## How it was verified

| Check | What it covers | How to run |
|---|---|---|
| Unit tests (90) | storage, hash tree, tokens, Go fixtures (token, profile, cache file), pdf export, ics, email, mqtt, cli | `cargo test` |
| Parity (247 steps) | the same tablet + web ui session against the Go binary and the Rust binary, responses compared; then each server on the other's data directory | `tests/parity/run.sh <go binary>` |
| End to end (142 checks) | rmapi (pair, mkdir, put, mv, get, rm, both directions with the ui), the added features as two users, mqtt.js signaling, the real ui in headless Chrome | `tests/e2e/run.sh <rmapi binary>` |
| Lint | `cargo clippy --all-targets -- -D warnings` is clean | |

`.github/workflows/rust.yml` runs all of it on push (jobs `test`, `parity`, `e2e`); all three passed on
GitHub's runners for commit `bd3b817`.

Result of the last parity run: 0 unexpected differences, 8 intended ones (listed in `KNOWN` in
`tests/parity/parity.py`, each a fixed bug described below).

Checked by hand once, not part of the scripts: HTTPS with a certificate (`TLS_CERT`/`TLS_KEY`), MQTT over
TLS, and sending an email through a local SMTP sink (HELO, From override, Reply-To, attachment).

### Not verified against the real thing

- a reMarkable tablet and the reMarkable desktop/mobile apps (sync, notifications, screenshare, passcode reset)
- real WebDAV and FTP servers (parsers and path handling are unit tested; the network code ran only against unreachable hosts)
- MyScript handwriting recognition (request signing is tested with a known HMAC vector)
- SMTP with TLS/STARTTLS and authentication
- the Docker image and the helm chart (the chart and `docs/` still describe the Go image)

## Module map

| File | Role |
|---|---|
| `src/main.rs`, `cli.rs`, `logging.rs`, `config.rs` | startup, `setuser`/`listusers`, logrus-style log lines, environment |
| `src/auth.rs` | the four JWT kinds (device, user, web, storage url) |
| `src/user.rs` | user profile yaml, argon2 passwords, device revocation |
| `src/storage/mod.rs` | paths, users, sync 1.0 documents |
| `src/storage/blob.rs` | sync 1.5 blobs, root generation compare-and-set, signed urls |
| `src/storage/tree.rs` | hash tree: index parsing/writing, mirroring what devices uploaded |
| `src/storage/docs15.rs` | server side edits of a sync 1.5 account (upload, folder, rename/move, delete, rmdoc) |
| `src/export.rs` | pdf export (`.rm` v3/v5 ink over the pdf) |
| `src/hub.rs` | notification websocket fan-out |
| `src/state.rs` | pairing codes, passcode resets, screenshare rooms (all in memory) |
| `src/db.rs`, `src/events.rs`, `src/s3.rs` | SQLite history, event bus (live stream, NATS), S3 mirror |
| `src/rm6.rs` | reader for `.rm` v6 pages |
| `src/api/features.rs` | endpoints of the added features |
| `src/mqtt.rs` | MQTT 3.1.1/5 broker for screenshare signaling (tcp, tls, websocket) |
| `src/integrations/` | webdav, ftp, local directory, webhook, ics calendar |
| `src/email.rs`, `src/hwr.rs` | send-by-email, MyScript proxy |
| `src/api/device.rs` | everything the tablet and apps call |
| `src/api/ui.rs` | `/ui/api` for the web ui |
| `src/api/mod.rs` | router, auth extractors, embedded ui |

For the feature phase: `Storage` is the only code that touches disk and `Hub` the only event path, so a
database, a blob backend and an event bus slot in behind those two.

## Features added

All of it is covered by `tests/e2e/features.py` (http api, two users) and `tests/e2e/ui.py` (the real ui
in headless Chrome); none of it has met a tablet yet.

| Feature | How it works | Where |
|---|---|---|
| Rename, move | Rename and Move buttons with a folder picker (upstream #500, #501). A folder can not go into itself. | `api/ui.rs`, `Documents/Folder.jsx` |
| Folder on upload, drag and drop | Already in the ui: files dropped on a folder's page are uploaded into that folder. | `Documents/Upload.jsx` |
| Users | Add, delete, change email and password were there; new: make admin / remove admin (an admin can not demote themselves). | `Admin/UserList.jsx` |
| Preview, v6 pages | Pages of current tablets (`.rm` v6) are drawn into the pdf the preview shows: layers in their order with hidden layers left out, typed text with its styles (heading, bold, bullets, check boxes), highlights, the page template, and each writing tool with its character. See "How v6 pages are drawn". | `rm6.rs`, `export.rs` |
| Archive, restore | Archive takes a document off the tablet and keeps it on the server (`users/<uid>/archive/<id>.rmdoc`); Restore puts it back where it was. Documents only, not folders. | `storage/docs15.rs`, `Archive/` |
| Share between users | "Share a copy": the other user gets their own copy at the top level, and their tablet is told to sync. Later changes are not linked. | `storage/docs15.rs`, `api/features.rs` |
| Realtime notifications | Server-sent events at `/ui/api/events/stream`. The document list refreshes when the tablet syncs or another tab changes something; notable events show as a toast. | `events.rs`, `LiveEvents.jsx` |
| Activity, sent emails, shares, devices | Activity page with four tabs. Devices can be unpaired from the web (revokes the token). | `db.rs`, `Activity/` |
| Pairing code refresh | The Connect page shows a new code once a device used the old one (upstream #479). | `Connect/` |
| Server log | Admin page shows the newest 500 log lines (upstream #480). | `logging.rs`, `Admin/ServerLog.jsx` |
| gzip | Pages, scripts and json are compressed; document downloads are not (upstream #477). | `api/mod.rs` |

Infrastructure:

- **Database:** SQLite at `DATADIR/rmfakecloud.db` holds the activity history, sent emails, shares, devices
  and the archive index. The sync data (blobs, root pointers, profiles) deliberately stays in files in the
  Go server's layout, so the parity run and the data directory interchange keep holding. Deleting the
  database loses history only.
- **Event bus:** in process by default. `RM_NATS_URL=nats://[token@|user:pass@]host[:4222]` also publishes
  every event to NATS as `rmfakecloud.<user>.<kind>` (kinds: `doc.uploaded`, `doc.changed`, `doc.deleted`,
  `doc.archived`, `doc.restored`, `doc.shared`, `doc.received`, `folder.created`, `email.sent`,
  `email.failed`, `device.paired`, `device.unpaired`, `sync`). This is the hook for rMObsidian and
  rMPaprika to react without polling. Tested against a stand-in server that checks the protocol frames,
  **not against a real NATS server**.
- **Blob storage:** local disk stays the working store. With `RM_S3_ENDPOINT`, `RM_S3_BUCKET`,
  `RM_S3_ACCESS_KEY`, `RM_S3_SECRET_KEY` (optional `RM_S3_REGION`, `RM_S3_PREFIX`) every blob, root pointer,
  profile and archived document is also copied to an S3 compatible bucket, a blob missing locally is
  fetched from it, and `rmfakecloud s3push` / `s3pull` catch up or restore a data directory. This is a
  **mirror, not S3-only storage**: syncing never depends on the bucket. The request signing passes the AWS
  documentation's example; the rest ran against an in-memory stand-in, **not against MinIO or AWS**.

Limits to know:

- Archive, restore and sharing need a sync 1.5 account (the default); accounts on the old protocol get a clear refusal.
- v6 rendering is a reconstruction, not the tablet's own renderer; see the limits under "How v6 pages are drawn".
- Sharing is a copy, not a live shared document. The tablet's sync model has no shared documents.
- The upstream feature stack #465 to #495 is one 20,000-line rework of the Go server and its ui. It was not
  ported line by line; the features above that overlap it were written for this code base. Not done from
  it: templates browser (#466), EPUB viewer (#467), admin "su" (#470), theme options (#492).
- Left out as agreed: OIDC (#386, #454), passkeys (#475, #489), Google Drive (#241), OPDS (#417).

## How v6 pages are drawn

Checked against the sample pages of rmc (`tests/fixtures/rm6`, MIT) by rendering them and looking at them;
`RM_VISUAL_OUT=/tmp/out cargo test visual -- --ignored` writes them as pdf. **Not yet compared with a real
Paper Pro Move page side by side.**

- **Layers:** the scene tree is read, groups are drawn in their sequence order (bottom layer first) and a
  layer hidden on the tablet is left out, as in the tablet's own export.
- **Typed text:** read in its true order (it is stored as a CRDT), with paragraph styles and inline bold and
  italic. It is set in the pdf's built-in Helvetica, because the tablet's font can not be shipped. Line
  breaks are computed with Helvetica's widths, so a long paragraph can break at a different word than on
  the tablet. Characters outside Western European (WinAnsi) show as `?`.
- **Ink next to text** is stored relative to the text line it belongs to and is moved there. The line
  pitch (70 units, headings 150) comes from rmc's measurements.
- **Templates:** the tablet does not sync its template images, so backgrounds are drawn from the template's
  name: lines, margin, checklist, grid and dots, in small, medium and large. Other templates (planners,
  music, perspective ...) stay blank and the server log names them (`page template "..." is not one this
  server can draw`), which is the list to extend.
- **Tools:** after rmc's pen models. Ballpoint: thicker and darker with pressure. Marker and calligraphy
  pen: width follows the tilt. Paintbrush: thins out when moved fast. Pencil and mechanical pencil: painted
  with a graphite grain tile (three densities by pressure) instead of a solid colour. Highlighter and
  shader: see-through, drawn as one path. Colours are the tablet's palette, or the exact colour when the
  page stores one.
- **Paper size:** each sheet is as large as the screen of the tablet the page was written on. The size is
  taken from the page itself (newer tablets write it), else from the document's settings
  (`customZoomPageWidth` / `Height`), else from `RM_PAGE_SIZE` (for example `954x1696` for a Paper Pro Move,
  `1620x2160` for a Paper Pro), else 1404 x 1872 (reMarkable 1 and 2). A Paper Pro Move on 3.29 writes
  820 x 1458 into its pages. The server log says which one was
  used: `page 1: paper 954x1696 (from the page)`.
- **Lists:** bullets (a dot, then a ring, then a dash), check boxes and numbered lists, each at any depth. The codes for numbered lists and
  for indented items (8 to 11, with the depth in a value next to them) are not in any public description of
  the format; they were read off a page written on a Paper Pro Move with software 3.29
  (`tests/fixtures/rm6/move_lists.rm`). Numbers are drawn 1. / a. / i. by depth, **which is a convention,
  not checked against the tablet**. A style code the server does not know is drawn as plain text and named
  in the log (`text style code N is not known`).
- **Taps** (the dot on an i, a full stop) are filled dots; as zero-length lines the browser's pdf viewer
  left them out.
- **Long pages:** a page scrolled beyond the screen gets a longer sheet.
- Not drawn: pasted images, and the eraser's effect on older (v3/v5) files beyond what the tablet already
  removed.

## The web ui

Rewritten without Bootstrap: plain css with a small set of own components (`ui/src/ui`), React and
react-router as before, fonts bundled (no request leaves the server). Light and dark follow the device, the
button next to the user name overrides it.

| Where | What |
|---|---|
| My files | One list per folder, breadcrumb on top, search over all names, sorting by column, Upload button, and files dragged in from the computer: dropped on a folder row or a breadcrumb they go there, anywhere else into the open folder (a small note at the bottom says where). Rows can be dragged onto a folder or a breadcrumb to move them (ticked rows travel together). Each row has a menu (rename, move, share a copy, archive, move to trash); ticking rows puts the same actions, with Download, where the search and upload controls were, so the list does not move. Download is also in each row's menu and asks for the format (pdf with the notes, or `.rmdoc`); several ticked documents are saved one after the other. A dragged row shows its icon and name. |
| Reader | A document opens as a sheet with page controls (arrow keys work), download as pdf or `.rmdoc`, and the same actions. It reloads when the tablet syncs. |
| Trash | What was deleted here or on the tablet. Put back, delete forever, or Empty trash. **Change:** deleting in My files now moves to the trash (as the tablet does) instead of deleting at once. |
| Archive, Activity | As before; the device list moved to Devices. |
| Devices | Pairing code with the steps, and the paired devices with Rename and Unpair. A name is kept on the server only (`PATCH /ui/api/devices/{id}`), the device is not told. The sidebar shows the device that synced last. |
| Integrations, Users and server, Account | Lists with dialogs. An admin can change a user's name, their own included (`newUserId` on `PUT /ui/api/users`): the account's folder and history move to the new name and the user signs in with it. Former names are kept in `users/.renamed.json`, so sessions and paired tablets, whose tokens carry the old name, keep working; a former name is not given to another account. Screen share can need the tablet's next token refresh (up to three hours, or a restart of the tablet) after a rename. With the S3 mirror on, run `s3push` afterwards; the copies under the old name stay in the bucket. |

`tests/e2e/ui.py` walks all of it in headless Chrome, including dark theme and a phone-sized window.

Fixed on the way: adding a user and setting a user's password from the web page did not work in the Rust
server (the page sends `newPassword`, the server only took `newpassword`; Go matched either).

## Intended differences from the Go server

Fixes (the parity run flags each one as a known difference):

- A float `textScale` in `.content` no longer breaks pdf export (upstream PR #499). Tablet json is parsed leniently everywhere.
- Renaming from the ui keeps the metadata fields the server does not know (tags, …) and writes the correct file size into the index. Go dropped the fields and left a stale size.
- Documents uploaded through the ui report their real type (`pdf`/`epub`), not the file name.
- Unpairing revokes the device token; device tokens now carry `iat` (upstream PR #517, issue #502).
- A new account gets a real empty root on its first sync v4 request (upstream PR #512).
- The browser extension's CORS preflight is answered without a token (issue #384; plausible fix, not tried with the extension).

Other deliberate changes:

- After a rename, move, delete or new folder in the ui the tablets are told to sync. Go only did that after uploads.
- pdf export keeps every page of the pdf and puts ink on the page it belongs to (PR #484, issues #228/#236), turns ink on landscape pages (PR #483, issue #286), and skips pages it cannot draw instead of failing the export.
- Files are written to a temp file and renamed, so a crash cannot leave half a blob or profile.
- Security: the password hash is no longer returned by `/ui/api/register` and `/ui/api/profile`; creating a user cannot overwrite an existing one; local directory integrations cannot escape their root (`..`) and cannot be repointed from the ui; screenshare rooms and passcode reset ids are bound to the account that created them; json request bodies are limited to 4 MiB; the MQTT ACL is checked on delivery as well as on subscribe.
- WebDAV always uses `Depth: 1` (issue #496) and uploads with a plain `PUT` with a length (issue #461).
- Document sizes of 0 in the index fall back to the sum of the files (issue #349).
- Half a TLS configuration (only one of `TLS_CERT`/`TLS_KEY`) stops the server at startup (PR #511).
- Emails: the html body is really quoted-printable encoded and non-ascii headers are RFC 2047 encoded.
- `/health` prints `Working, N clients` without the Go runtime numbers.
- Files next to `index.html` (`/pdf.worker.js`) are served; Go answered with the index page.

Kept on purpose, although questionable: user ids lose `-` and other characters outside
`[a-zA-Z0-9.@A-Z[\]^_]` (the Go sanitizer's regex quirk; changing it would orphan existing accounts),
`/sync/v3/check-files` reports nothing missing, the Dropbox integration is the same empty stub.

## Gaps

- The MQTT broker is new code: QoS 2 is delivered as QoS 1, no retained messages, sessions or wills. Signaling does not use them, but the desktop app was not tried.
- Not ported: `cmd/history2git15`, `cmd/relinkfile15`, `cmd/testclient`.
- `LOGFORMAT=json` prints `level`, `msg`, `time` only.
- ICS: recurrence expansion uses the `rrule` crate; odd feeds may differ from the Go library.
- Release workflows (`release.yml`, `dockerhub.yml`), the Makefile, the helm chart and `docs/` still target the Go build.

## Upstream pull requests and issues

Caveat: GitHub's api for `ddvk/rmfakecloud` was not reachable from the session and the web list was a copy
from early November, so "open" below is derived from the pull request branches (anything not an ancestor
of `master`). Several of those were in fact merged as squashes; they are marked "in master".

Fixes and improvements, all in the Rust server:

| PR | What | Note |
|---|---|---|
| #434 | custom MyScript host | in master |
| #455 | split ICE server `urls` for the tablet | in master |
| #483 | turn ink on landscape pages | ported |
| #484 | keep every page when exporting | ported |
| #486 | Firefox USB screenshare recovery | ui patch applied |
| #499 | float `textScale` | ported (lenient parsing) |
| #505 | buffer per-device notifications | in master |
| #506 | 412 on a stale root generation | in master |
| #507 | 3 days of calendar events | in master |
| #509 | cli creates sync 1.5 users | in master |
| #511 | refuse half a TLS config | ported |
| #512 | real empty root for new accounts | ported |
| #517 | revoke device token on unpair | ported |
| #520, #521, #522 | screenshare offer wait, MDM 204, localfs provider name | in master |

Issues: #502, #496, #461, #485, #349, #286, #228, #236 are addressed as described above (#496 and #461
untested against a real server); #384 has a plausible fix. #482 and #373 are setup problems on the device
side (certificates, proxy, hosts file) with nothing to change in the server beyond the MDM answer already
in master. #230 (opening notebook pdfs) probably improves with the export changes; not reproduced.

Held for the feature phase because they implement items of the feature list:
#500 (rename in the ui), #501 (move in the ui), #490 (drag-and-drop upload), #491/#492 (user admin forms),
#469/#493 (device list), #465/#471/#473/#478/#488 (preview), #392/#403/#441/#464 (v6 rendering),
#386/#454 (OIDC), #475/#489 (passkeys), #417 (OPDS), #241 (Google Drive), #468/#479 (pairing ux),
#477 (gzip), #480 (log viewer), #495 (sorting).
Feature requests in the issues: #106 webhooks, #9 encryption at rest, #233 SSO, #255 v6, #351 OCR,
#376 WebDAV as storage, #381 mobile app, #412 sorting, #189 paperless, #451 helm OCI.

Not applied: documentation-only pull requests (#370, #406, #409, #436), #418 (devcontainer),
#161 (configurable default host, 2022), #13 (obsolete), #460 (strips the ui), the dependabot bumps
for Go modules (no longer relevant) and for the ui (left for a separate dependency update).

## Device checklist

Use a copy of your data directory and the same `JWT_SECRET_KEY`, `STORAGE_URL` and certificate setup
as today.

1. Start the Rust server on the copy. The tablet, still paired, shows the cloud as connected (Settings, Check sync).
2. Create a notebook on the tablet, write a page. It appears in the web ui within seconds.
3. Upload a pdf in the web ui. It appears on the tablet without a manual sync.
4. Rename and move that pdf in the web ui. The tablet follows.
5. Annotate the pdf on the tablet, sync, open it in the web ui: the ink is there, in the right place and colour. Open a pure notebook too: template, typed text, layers, and a line with each tool (the pencil is grainy).
6. Delete a document on the tablet. It disappears from the web ui.
7. Unpair the tablet (Settings, Account), then pair again with a new code from the web ui.
8. If you use them: an integration (browse, download, upload), send by email, screenshare from the tablet to the web ui, handwriting conversion.
9. Run rMObsidian and rMPaprika against it for a day.
10. Read the server log for `level=error` lines (Admin page, Server log).
11. Rename and move a document with the buttons in Documents; the tablet follows.
12. Archive a document: it leaves the tablet. Restore it from the Archive page: it comes back in its folder.
13. With a second user that has a paired device: Share a document; it appears on their tablet.
14. Leave Documents open and create a notebook on the tablet: the list updates by itself.
15. Activity page: the history and sent emails. Devices page: the list (try Unpair on a device you can pair again).
16. Move a document to the trash in My files: it goes to the tablet's trash. Put it back from Trash.
17. Users and server: add a user, sign in as that user in a private window.
