# rmfakecloud in Rust: status and hand-off

This branch (`rust-rewrite`) replaces the Go server with a Rust one. The web ui (`ui/`, React) is unchanged
and is embedded into the binary. The Go sources are still in the tree as the reference the Rust server is
tested against; they can be deleted once you no longer want the parity run.

**Stop point reached:** the server is rewritten, the upstream fixes are ported, nothing from the feature
list (users/sharing ui, database, blob storage, broker, rMObsidian, rMPaprika) has been started.

**Not done by anyone yet: a sync with a real tablet.** Everything below was verified with a scripted
tablet session, the rmapi client, mqtt.js and the real web ui in headless Chrome. Run the device checklist
at the end before trusting it with your documents, on a copy of your data directory.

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
| Unit tests (59) | storage, hash tree, tokens, Go fixtures (token, profile, cache file), pdf export, ics, email, mqtt, cli | `cargo test` |
| Parity (247 steps) | the same tablet + web ui session against the Go binary and the Rust binary, responses compared; then each server on the other's data directory | `tests/parity/run.sh <go binary>` |
| End to end | rmapi (pair, mkdir, put, mv, get, rm, both directions with the ui), mqtt.js signaling, the real ui in headless Chrome | `tests/e2e/run.sh <rmapi binary>` |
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
| `src/mqtt.rs` | MQTT 3.1.1/5 broker for screenshare signaling (tcp, tls, websocket) |
| `src/integrations/` | webdav, ftp, local directory, webhook, ics calendar |
| `src/email.rs`, `src/hwr.rs` | send-by-email, MyScript proxy |
| `src/api/device.rs` | everything the tablet and apps call |
| `src/api/ui.rs` | `/ui/api` for the web ui |
| `src/api/mod.rs` | router, auth extractors, embedded ui |

For the feature phase: `Storage` is the only code that touches disk and `Hub` the only event path, so a
database, a blob backend and an event bus slot in behind those two.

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

- `.rm` v6 (all current tablets, including the Paper Pro Move on 3.29): ink is **not rendered** in pdf export. The Go server has the same gap. This is the renderer discussed for the feature phase.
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
5. Annotate the pdf on the tablet, sync, download it in the web ui. The pdf opens (ink is missing: v6).
6. Delete a document on the tablet. It disappears from the web ui.
7. Unpair the tablet (Settings, Account), then pair again with a new code from the web ui.
8. If you use them: an integration (browse, download, upload), send by email, screenshare from the tablet to the web ui, handwriting conversion.
9. Run rMObsidian and rMPaprika against it for a day.
10. Read the server log for `level=error` lines.
