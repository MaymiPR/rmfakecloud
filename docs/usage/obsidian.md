# Obsidian

The server keeps a reMarkable and an [Obsidian](https://obsidian.md/) vault in step, the way
[rMObsidian](https://github.com/MaymiPR/rmobsidian) does, without a server of its own:

- **Notes to the reMarkable.** The notes of the vault folders you choose arrive on the reMarkable as PDFs the size of
  its screen, in its folder **Obsidian**, with the same folders below it. An edit in Obsidian redraws the PDF.
- **Notebooks to the vault.** The notebooks of the reMarkable folders you choose become notes in the vault's folder
  **reMarkable**: one note per notebook, one note per page with the page's image and its typed text.
- **Edits back.** Text typed into a page note goes onto that reMarkable page; a new page note named like the next page
  becomes a new page.
- **Editing a note on the reMarkable.** A sent note can be switched to a notebook holding its text, which the
  reMarkable's keyboard edits; what is typed there goes into the note. The switch back draws the PDF again.
- **Handwriting back.** Pages written or highlighted on a sent note are shown in that same note, in a section at
  its end.

The vault is read and written where [Self-hosted LiveSync](https://github.com/vrtmrz/obsidian-livesync) keeps it, in
its CouchDB database, so the vault must sync with LiveSync. End-to-end encryption and hidden file names are supported.

## Connect

1. In Obsidian, open **Settings**, **Self-hosted LiveSync**, **Setup**, and choose **Copy current settings as a new
   setup URI**. Pick a passphrase for the URI.
2. In the web app, **Integrations**, **Add integration**, kind **Obsidian vault**. Paste the URI and the passphrase
   picked in step 1 (not the vault's encryption passphrase), then **Connect the vault**.

LiveSync offers a time-limited URI and a compatible one, and the server opens both. A time-limited URI opens until the
end of the week it was made, Thursday 00:00 UTC; after that, copy a new one.

When the database runs beside the server, for example as another container on the same Docker network, the server can
reach it by its own address there: open **The database is reached another way from this server** and give it, such as
`http://couchdb:5984`. The devices keep using the address in the URI.

The server opens the database before it keeps anything, and says what is wrong when it cannot: a database LiveSync has
not set up yet, a wrong passphrase, or an address the server cannot reach. The vault's address and keys are kept on the
server for your account only, in `users/<name>/obsidian/config.json` (readable by the server alone). The vault's
settings open; later, the **Obsidian** row in **Integrations** opens them again.

Nothing syncs until you choose folders there.

## The Obsidian settings

![The Obsidian settings: the status, the pause and the folders](../screenshots/obsidian.png)

The page opens with what the sync last did, then **Pause everything** and the folders. Below are two rows that open a
page of their own (**Notes and notebooks**, **Removing**), the guide for the reMarkable's menu entries, and
**Advanced** last. Every part is shown open, as a titled group, and a setting says itself in one line. **Recent
activity** and the lists behind an alert open in a dialog. **Choose folders** opens the folder tree; nothing changes until **Save**. A vault folder is listed
once it holds a note, since LiveSync syncs notes, not empty folders.

| Part | What it does |
|---|---|
| Status | A dot before the page's name: filled while it runs, a ring when paused, a square when the last sync failed or something waits for you, dashed while it starts (its words are in its tooltip). Below it: why a sync failed; when it last synced and its last line; how many notebooks and notes sync; the recent activity. **Sync now** starts a pass at once |
| Removals waiting | More than five removals at once wait for **Allow these removals**: so many can be a fault (a vault briefly empty) rather than your doing |
| Changed in both places | Notes changed on the reMarkable and in the vault before the two met. **Compare** shows both; keep one, or keep both (every line of either version, once, in order) |
| What syncs | **Pause everything**; the vault folders to send and the reMarkable folders to bring in. A folder follows its parent until you choose for it |
| Notes and notebooks | Text size of the PDFs; whether handwriting comes back; switching a sent note to a notebook and back; whether edits in the vault change the reMarkable; whether typed pages get an image; whether the plugin shows list numbers as the reMarkable does |
| Removing | What happens when a copy is deleted (keep the original, bring the copy back, or delete the original too); trash or delete for good; the vault's trash with **Restore**; what no longer syncs, with **Sync again** |
| Switch notes on the reMarkable | A guide in three steps: the files of rMObsidian's tablet patch, the commands that put them on the reMarkable, the restart. Its heading says whether the reMarkable has used the menu entry |
| Advanced | When a note changes in both places: always ask; join what can be joined and ask about the rest; or join and let the reMarkable or the vault win the rest. The database; an address called after every good sync, at most once a minute (an [Uptime Kuma](https://github.com/louislam/uptime-kuma) push monitor, for example); **Disconnect** |

Every setting is written to the rMObsidian plugin's settings file in the vault (`reMarkable/rMObsidian settings.json`),
and the status to `reMarkable/rMObsidian status.json`, so the plugin, when installed, shows and changes the same
settings from inside Obsidian. The plugin is not needed.

A pass runs when a reMarkable syncs, a few seconds after the vault changes, and every two minutes. A note is sent once
it has been still for 10 seconds, an edited page note after 3 seconds.

## What lands where

| On the reMarkable | In the vault |
|---|---|
| `Obsidian/<folders>/<note>`: a sent note | `<folders>/<note>.md` |
| A PDF you wrote on, replaced because the note changed: the new PDF, with what you wrote on the same pages | the note's **Handwriting** section shows the new PDF |
| `Obsidian/Archive/...`: copies with handwriting, kept when their folder stopped being sent | |
| `<folders>/<notebook>` | `reMarkable/<folders>/<notebook>/<notebook>.md`: your own text above **## Pages**, the list of pages below it |
| | `reMarkable/<folders>/<notebook>/<notebook> Pages/Page 01.md`: the page's image, then its typed text |
| | `reMarkable/<folders>/<notebook>/<notebook> Images/Page 01-<hash>.svg` |
| Handwriting on `Obsidian/<folders>/<note>` | the section **Handwriting** at the end of `<folders>/<note>.md`, showing each page written on from `reMarkable/Ink/<folders>/<note>/PDF.pdf` |
| Handwriting on a note edited as a notebook | the same section, showing `reMarkable/Ink/<folders>/<note>/Notebook page 02.svg` for each page written on; on **Back to PDF** the notebook is kept with the note on this server and its handwriting stays in the section |

### Handwriting in the note

What is written on a sent note's document is shown at the end of the note itself. The note keeps its name and its
place, and no other note or folder is made for it:

```markdown
(the note's own text)

%% reMarkable handwriting: made by the server, edits here are replaced %%
## Handwriting

Page 2
![[reMarkable/Ink/Notes/Trip/Notebook page 02.svg]]
%% end of reMarkable handwriting %%
```

- The two `%%` lines are comments in Obsidian and do not show when the note is read. Everything between them is the
  server's: it is written again whenever the handwriting changes, and it is never sent to the reMarkable, drawn into
  the PDF or taken for an edit of the note.
- Text above the section is the note. Text typed below it is the note's too, and is kept.
- Only a section as the server wrote it is replaced. One that was written in, or whose last `%%` line was deleted
  or retyped, is yours from then on: it stays in the note as text, and the handwriting is written in a new section
  at the end. The same goes for a line of your own that starts as a `%%` line of the section does, and for the
  lines quoted in a code block. The log says when a note has such a section.
- The server writes a note only over the text it read. A note that changed in the vault a moment before is left as
  it is and gets its section at the next pass.
- Deleting the section deletes no handwriting. The next pass writes it again while the document is written on.
  Erasing the handwriting on the reMarkable takes it out of the note.
- A notebook's pages are shown as images, a PDF's as the page of a PDF with the handwriting drawn on it. The files
  are in `reMarkable/Ink/`, in a folder named as the note is in the vault. They are kept beside the vault's own
  attachments, not among them, so the attachment folder holds only what was put there by hand.
- After a switch the section shows the handwriting of both forms, the one on the reMarkable first: `PDF, page 1`,
  `Notebook, page 2`.
- A note that is being written in Obsidian gets its section once it has been still for 10 seconds.

### Handwriting stays on the PDF

A note's PDF is drawn again whenever the note changes, and at **Back to PDF**. What was written on the PDF before is
put on the new one, each page's handwriting on the page of the same number. The handwriting does not move with the
text: where the note grew or shrank above it, it sits over other lines than before.

The note says when that has gone far. The server keeps the words that were on a page when it first saw handwriting
there. When fewer than half of the words on the page now and then are the same, the page's line in the
**Handwriting** section reads **Page 2 (the note's text on this page has changed a lot since you wrote on it)**.
The handwriting itself is not changed or moved. The line loses the remark when the page holds mostly the same
words again.

Handwriting has no page on the new PDF when its page lies past the new PDF's end, or was added on the reMarkable
between the PDF's own pages. That handwriting stays in the note, under **Earlier PDF, page N**, and the PDF it is on
is kept with the note on this server. The log's line for the note says which pages.

An earlier PDF is kept with the note only while it holds something of its own. The server compares its page files
(each page's strokes and typed text, and its text highlights) with those of the PDF that followed it:

- Every page file is on the PDF that followed, byte for byte and on the same page: the earlier PDF is not kept.
  Nothing written is lost, because all of it is on the PDF that followed.
- Any page file differs or is missing there: the earlier PDF stays, whole, and **Versions** lists it by the time
  it was kept. That is the case for handwriting with no page on the new PDF, and for a page changed or erased
  since.
- A kept PDF the server cannot read stays, and so does the one before it.

The PDF that follows the last earlier one is the PDF a switch brings back, when one is kept, and after it the
note's PDF on the reMarkable. The first pass after an update goes once through the earlier PDFs kept before this
rule, in the same way. The server's log names each note it dropped one for.

A page file the server cannot read as strokes (one that holds only typed text, or one in a format newer than the
server) goes onto the new PDF as it is, like any other.

When a note is deleted, renamed or no longer sent, the drawing of its document leaves the vault with it. What its
section showed of earlier documents (**Earlier PDF**, **Earlier notebook**) stays in `reMarkable/Ink/`. The documents
kept with a note that is no longer sent go to **Archive**; those of a note deleted in the vault are deleted with it.

### Handwriting from the PDF, in the notebook

**Edit as notebook** puts what is written on the note's PDF into the notebook. The notebook's first page is the
note's text. After it comes one page for each page of the PDF that has strokes on it, holding those strokes and
nothing else, at the width of the notebook's page. The reMarkable's layers menu names their layer after the page
they come from: **From the PDF, page 2**. The strokes are strokes: they can be erased, moved and added to.

**Back to PDF** puts them back onto their page of the PDF, and the PDF has the note's pages only:

- A page left as it was changes nothing on the PDF.
- A page where something was erased or added replaces the handwriting of its PDF page with what the page shows.
  The PDF as it was before stays kept with the note, under **Versions**.
- A page with everything erased leaves its PDF page without handwriting.
- A page deleted on the reMarkable leaves its PDF page as it was.

While the note is a notebook, its **Handwriting** section shows those pages as the notebook's pages. Typed text on
a PDF page, and a page file the server cannot read as strokes, do not go into the notebook: they stay on the PDF
and return with it.

### A vault from before the Handwriting section

Earlier versions of this server brought handwriting back as notes of their own: `<note> (ink).md`,
`<note> (ink notebook).md` and one with a date for each document a switch or a change put away, in a folder named
as the note, into which the note itself was moved. Their drawings were files directly under `reMarkable/Ink/`.

A vault that still has them shows **Handwriting is shown inside each note now** on the Obsidian page.
**Show what would change** lists, note by note, what the fold does, and changes nothing: the notes moved, the ink
notes and drawings taken out by path, the drawings that move with a note and the notes whose section is written
again. **Fold into one note each** asks the server for that list, says how many notes and drawings it holds, and
folds exactly that: when the vault changed in between, so that the fold would do something else, the server does
nothing and says to look again. It does:

| Before | After |
|---|---|
| `<folders>/<note>/<note>.md` | `<folders>/<note>.md`, when nothing else of yours is in the folder and no other note has that name |
| `<note> (ink).md` or `<note> (ink notebook).md` that the earlier version drew from the document now on the reMarkable | taken out; the note's section draws that document itself |
| An ink note with a date, one of another document, or one whose document the earlier version did not record | taken out; its pages are shown in the note's section as **Earlier notebook 2026-12-13 1417, page 2** (or **Earlier PDF**, **Older PDF**, **Older notebook**) |
| The drawings those ink notes showed, under `reMarkable/Ink/` | taken out; the ones still shown move to `reMarkable/Ink/<folders>/<note>/` |
| An ink note whose note is gone or is no longer sent, or whose pages the server cannot read | left as it is, with its drawings |
| A drawing under `reMarkable/Ink/` that a note or a canvas of yours still shows | left where it is |

A drawing counts as shown when a note that stays links or embeds it as a wiki link (`[[Trip.pdf]]`,
`[[Notes/Trip.pdf]]`, the whole path) or as a Markdown link (`![](reMarkable/Ink/Notes/Trip.pdf)`), or when a
`.canvas` file has a card for it. Two ink notes of one note that would get the same name in the section (two
without a date) are both shown, the second as **Older PDF 2**.

Everything the fold takes out of the vault is saved first, as one zip on this server with each file at the path it
had and a list of what was done (`FOLDED.txt`). **Advanced** offers it as a download: unzipped into the vault, the
files are back where they were. The fold writes one line per note to the server's log. A note that stays in its
folder keeps syncing there.

A fold that is cut short (the server stops, or the vault cannot be reached) is finished at the next pass: the moves
it planned are on the server's disk before the first of them, so a note that was already moved is the same sent
note at its new place.

The reMarkable folders **Obsidian** and **Kitchen** (rMPaprika's recipes) are never brought into the vault. A notebook
whose note starts with the front matter `remarkable: frozen` is left as it is.

## Notes as PDFs

Obsidian's own syntax is drawn: embedded images and notes (two levels deep, a heading or a block of a note), wiki links
as their label, highlights, tags, callouts in their type's colour, check boxes, tables, footnotes, strikethrough and
code with colours. Maths is written with Unicode symbols (Greek letters, operators, fractions as a/b, simple sub- and
superscripts). Mermaid, Dataview and other plugin blocks need Obsidian to draw them; they show as written, under a
label. Images in PNG, JPEG, GIF, WebP and BMP are drawn; an SVG image shows as its name.

## Edits from the vault

Bold and italic reach the reMarkable a step after the words they mark (the reMarkable applies a formatting code only
to letters it already has), so a page with new bold words changes twice, about 10 seconds apart. Ticking a check box
ticks the boxes below it, as on the reMarkable. Handwriting on a page is never touched.

When the same page changed on the reMarkable too, the setting **When a note is changed on the reMarkable and in the
vault** decides: the reMarkable's version goes into the note and yours is kept beside it as `<note> (copy).md` until you
choose, or edits in different places are joined.

## Editing a note on the reMarkable

**Edit as notebook** (on the Obsidian page, in the plugin, or from the reMarkable with the patch below) swaps the PDF
for a one-page notebook holding the note's text. Tables, images, code and other blocks the reMarkable cannot show are a
one-line stand-in such as `{table 1: shown in the PDF, edit it in Obsidian}`; they stay in the note as they are, also
when the stand-in is deleted. **Back to PDF** draws the PDF from the note as it is then; a notebook written on becomes
a PDF of the notebook as it looks, typed text and handwriting, and the notebook is kept with the note on this server,
off the reMarkable. **Edit as notebook** again brings that same notebook back with its handwriting; a note edited in
Obsidian meanwhile is typed into it, as any edit made in Obsidian is. A PDF written on is kept with the note in the
same way, and **Back to PDF** puts what was written on it onto the new PDF, page for page; the reMarkable never holds
a second copy of a note. The handwriting of either form stays in the note's
**Handwriting** section. A form kept this way is not listed on the **Archive** page. It goes there when its note is no
longer sent. When the note is deleted in the vault, every form of it is deleted for good.

**Sent notes**, under **Notes and notebooks** on the Obsidian page, lists every sent note by name, with its folder
beside it. **Find a note** searches names and folders, **All**, **PDF** and **Notebook** show one form at a time, and
the list shows 50 notes at a time. Each note has a switch with its two forms, **PDF** and **Notebook**: the pressed
side is the form the note has on the reMarkable, and clicking the other side switches it (the same as **Edit as
notebook** and **Back to PDF**). **Archive** is in the note's menu.

A note whose other form is kept is marked **+ notebook** or **+ PDF** after its name. **Versions**, in the note's
menu, lists what is kept with it and since when: the notebook that **Edit as notebook** brings back, the PDF whose
handwriting goes onto the next PDF, and any put away earlier. **Download** saves one as an `.rmdoc` file, which the
web app's upload takes. **To Archive** moves one into **Archive**, where
**Restore** puts it on the reMarkable as a document of its own; it then no longer comes back with a switch.

The plugin's **Edit as notebook** on a note that is not on the reMarkable yet (one written a moment ago, in a
folder that is sent) waits for the note to be sent and is carried out in that same pass. A switch that has waited
ten minutes is refused, and Recent activity says why.

Without the patch, the reMarkable's own tags do the same: tag the sent document `Edit` for a notebook, remove the tag
for the PDF.

### The switch in the reMarkable's menu

rMObsidian's patch for reMarkable software 3.29.1 (it needs [xovi](https://github.com/asivery/xovi) with
qt-resource-rebuilder) adds **Edit as notebook** and **Back to PDF** under **More** for a document held in the
reMarkable's Obsidian folder. It asks this server, at your address followed by `/obsidian`.

![The guide: download the files, copy them to the reMarkable, restart xovi](../screenshots/obsidian-guide.png)

1. In the Obsidian settings, open **Switch notes on the reMarkable** and choose **Download the files**. Four files
   arrive: `config.qml`, which holds this server's address, a token made for it and the vault address its
   **Send to vault** sends to; `archive-cloud.svg` and
   `archive-server.svg`, the icons of the two archive entries in the **More** menu; and `rmobsidian-3.29.qmd`, the
   menu entry itself. The entry is fetched from rMObsidian's repository at the commit this server is made for, so
   the two cannot drift apart; the step names that commit and links the file.
2. Give the reMarkable's address (`10.11.99.1` over the USB cable), open a terminal in the folder the four files are
   in, and run the commands shown. They use [ssh](https://man.openbsd.org/ssh) and [scp](https://man.openbsd.org/scp)
   and ask for the reMarkable's SSH password (under **Settings**, **Help**, **About**, **Copyrights and licenses**):

   ```sh
   ssh root@10.11.99.1 "mkdir -p /home/root/.config/rmobsidian /home/root/xovi/exthome/qt-resource-rebuilder"
   scp config.qml archive-cloud.svg archive-server.svg rmobsidian-3.29.qmd root@10.11.99.1:/tmp/
   ssh root@10.11.99.1 "cd /tmp && mv config.qml archive-cloud.svg archive-server.svg /home/root/.config/rmobsidian/ && chmod 600 /home/root/.config/rmobsidian/config.qml && mv rmobsidian-3.29.qmd /home/root/xovi/exthome/qt-resource-rebuilder/"
   ```

3. Restart xovi.

A step is marked done when the server has seen it: a `config.qml` was made, the reMarkable asked. Once the reMarkable
has used an entry the guide is one line that says when, and **Steps** opens its steps in a dialog. **Download the menu entry and icons** fetches
those three files again without touching the token. A new `config.qml` replaces the old one: the page asks before it
makes one, since the file on the reMarkable stops working until the new one is in its place. The
server answers the patch at `/obsidian/api/switch`; it needs no other port.

The entry asks for what the document becomes, a notebook or a PDF, so a tap repeated before the reMarkable has synced
changes nothing more. Each switch puts a new document in the place of the old one, which the reMarkable brings at its
next sync: close the document that was held.

While **Pause everything** is on, nothing is switched, since a notebook made then would not be kept in step with its
note. A switch that cannot finish, for example because the vault does not answer, leaves the note as it was, or sends
its PDF again at the next sync.

### Any PDF or notebook

The same two entries switch every PDF and notebook on the reMarkable, not only the notes sent from the vault.
`config.qml` holds `property bool everyDocument: true`, which tells the menu entry to show them for any document.

- **Edit as notebook** on a PDF makes a notebook with one page for each PDF page. Each page holds its PDF page's text
  as typed text, read as it is and never as Markdown. It also holds the PDF page's handwriting in a layer named after
  that page ("From the PDF, page 2"). A page without text, as a scan has, is blank apart from its handwriting. The
  PDF leaves the reMarkable and is kept whole on the server.
- **Back to PDF** brings that same PDF back, with the handwriting of each notebook page on its PDF page: what was
  there, what was written since, without what was erased. A PDF page that nothing changed on keeps its own file. On
  a page with highlights of the PDF's text, the notebook's new strokes go into a layer named "From the notebook" and
  the highlights stay. A stroke of the PDF's own erased in the notebook stays there when it shares a layer with a
  highlight, and the log says so.
- The notebook is kept on the server in turn, with what was typed in it, its pages of its own and its hidden layers,
  without the strokes that went onto the PDF. The next **Edit as notebook** brings it back with the PDF's handwriting
  as it is then. A switch there and back with nothing changed rewrites nothing.
- A notebook made on the reMarkable becomes a PDF of its pages, drawn with their templates and typed text. Its strokes
  are on the PDF's pages as strokes, so they can still be erased and moved; the notebook is kept and comes back the
  same way. A notebook brought into the vault keeps its notes there while it is a PDF, as an archived notebook does,
  and is brought in again once it is back.

A PDF locked with a password, or one that cannot be read, is refused with the reason, and nothing changes. Ebooks
and folders are not switched. The kept forms are in `switched/` of the account's folder on the server. **Pause
everything** does not hold these switches, as they are not kept in step with the vault.

## Archiving on the server

A document can go to this server's archive (the web app's **Archive**, where **Restore** brings it back), off the
reMarkable:

- in the Obsidian settings, **Notes and notebooks**, **Sent notes**, **Archive** in a note's menu;
- in Obsidian with the rMObsidian plugin, **Archive on the server** in a note's right-click menu or the command
  palette, for a sent note or a note made from a notebook;
- on the reMarkable with rMObsidian's menu entry, **Archive on the server** under **More**, for any one held document.
  It asks this server at `/obsidian/api/archive` with the same token as the switch.

The note it came from or went to stays in the vault and no longer syncs; it is listed under **Removing**, **No longer
synced**, where **Sync again** sends a new copy.

## Status and pause for the reMarkable

Two more addresses answer a patch on the reMarkable, such as a panel in its cloud settings:

- `GET /api/v1/status` (also `/obsidian/api/status`) answers `{"ok": true, "version": "..."}` to anyone, and nothing
  about an account. With the switch's token as `Authorization: Bearer <token>` it adds `"paused"`: whether
  **Pause everything** is on. A token the server refuses gets 401.
- `POST /obsidian/api/pause` with `{"paused": true}` or `{"paused": false}` and the same token turns **Pause
  everything** on or off, as the Obsidian settings do, and answers `{"ok": true, "paused": ...}`. The log says it was
  asked for from the reMarkable.

## From the reMarkable into the vault's inbox

Two ways put what the reMarkable draws itself into the vault, under `Inbox/reMarkable/`. A file of the same name
already there is never written over: the new one gets a number.

- **Send by email:** on the reMarkable, **Share**, **Send by email** to the vault address the Obsidian settings show
  (with **Copy**), for example `obsidian@vault.invalid`. The PDF, PNG or SVG the reMarkable makes arrives as it is,
  with its ink exactly as the reMarkable shows it. The reMarkable remembers the address after the first time. With a
  vault linked, the reMarkable is offered **Send by email** even when the server has no SMTP; other recipients of
  the same email need SMTP ([CONFIGURATION.md](../CONFIGURATION.md#sending-to-the-obsidian-vault)).
- **A messaging integration:** in **Integrations**, **Add integration**, **Obsidian vault inbox**. A page shared to
  it on the reMarkable arrives as an image, with a note of the same name that shows it.

## The vault under Import files

In **Integrations**, **Add integration**, **Obsidian vault files**, with a name such as "Obsidian". The reMarkable
then lists the vault under **Import files**, read through the same link as the sync, an end-to-end encrypted vault
included:

- its folders and the PDF and EPUB files in them, which open and import like any other; notes are not listed;
- nothing in `.obsidian/`, `.trash/` or any other folder or file whose name starts with a dot, and nothing outside
  the vault: such a path is refused;
- what the reMarkable saves to it goes into `Inbox/reMarkable/`, whichever folder was open, under its own name; a
  file of that name already there is kept and the new one gets a number.

A vault the server cannot read, for example after the passphrase changed, is refused with the reason, such as
"cannot decrypt: wrong passphrase, or damaged data".

## The Home cloud panel on the reMarkable

[`tablet/homecloud-3.29.qmd`](../../tablet/homecloud-3.29.qmd) changes the reMarkable's **Settings**, **Cloud**,
for software 3.29.1 with [xovi](https://github.com/asivery/xovi) and its qt-resource-rebuilder. The page reads:

1. **Home cloud**: the reMarkable's own **Cloud connection** panel under this name, its **Check sync** button
   labelled **Sync now**. What the button does and the sync result it shows stay the reMarkable's. Its description
   is this server's line: `rmfakecloud: online (1.1.0, 450659f)` with the version and the commit the image was built
   from, `rmfakecloud: syncing (...)` while the reMarkable syncs, or that the server refused the token, cannot be
   reached (`offline`) or answered with an error.
2. **Obsidian sync**: how the account's Obsidian sync stands, for example `LiveSync: connected (database generation
   13), last sync 2 min ago`. The state is `connected`, `syncing` (a pass is running), `paused`, `the last sync
   failed`, `cannot reach the database` or `starting`; the last sync is the last pass that finished without an error since the server
   started, within the hour as minutes ago, else as a clock time. The database generation is the one LiveSync marked
   the database with; the server does not know which version of the LiveSync plug-in wrote it. The switch is on
   while the sync runs and off while it is paused: it is **Pause everything**.
3. **Paprika sync**: how the account's [Paprika](paprika.md) sync stands, for example `Paprika: connected, last
   sync 2 min ago`; also `syncing`, `cannot reach Paprika`, that Paprika refused the login or asked for fewer
   requests, or `starting`. It has no switch.

The page reads the address and token of the menu entry's `config.qml`; without that file the panel keeps the
reMarkable's own description. **Obsidian sync** shows only when the server answers with the account's Obsidian
state, which only an account with a linked vault has: the menu's token is made on the Obsidian page. **Paprika
sync** shows only for an account that also has Paprika connected; the server says only which state it is in, never
anything of the Paprika account.

The page asks the server (`GET /api/v1/status` with the token) when it opens and every 30 seconds while it stays
open. To install it, copy it next to
the menu entry's patch and restart xovi:

```sh
scp homecloud-3.29.qmd root@10.11.99.1:/home/root/xovi/exthome/qt-resource-rebuilder/
```

## A state file that cannot be read

The server keeps what it synced in `users/<name>/obsidian/state.json` and `users/<name>/notes/records.json`, and
writes each only when it changed. When one of them is there and cannot be read (a cut-off write, a damaged disk),
the vault's sync does not start: the Obsidian page shows the file's name and the reason, and the file is left as it
is. Put a good copy in its place, or move the file away to start without it; without it every note is sent and
every notebook brought in again.

## The log

Every change the integration makes is a line in the server's log, also with `LOGLEVEL=warn`, and each line names what
it was made for in square brackets: `pass 12` (a sync pass), `menu 3f9a1c` (a request from the reMarkable's menu),
`web 77b0e2` (the web app) or `plugin request <id>` (the plugin). A request is logged as it comes in (`asked for:`)
and as it is answered, and every document made, moved, archived, trashed or deleted between the two is logged with
its id:

```text
obsidian (alice) [menu 3f9a1c]: asked for: switch document 0f3a9c1e-... to notebook
obsidian (alice) [menu 3f9a1c]: document 0f3a9c1e-...: deleted ("Obsidian/Notes/Trip")
obsidian (alice) [menu 3f9a1c]: document 5b7d2e40-...: made, a notebook at "Obsidian/Notes/Trip"
obsidian (alice) [menu 3f9a1c]: Edit: Notes/Trip.md: now a notebook on the reMarkable (0 table(s), image(s) or other blocks shown as stand-ins)
obsidian (alice) [menu 3f9a1c]: answered: document 0f3a9c1e-... is switched to notebook
```

The lines hold the names of notes, documents and folders. They never hold a token, the address called after a sync,
the vault's keys or what a note says. `LOGLEVEL=error` leaves them out.

## Moving from the rMObsidian Server

The rMObsidian Server and this integration must not run at the same time on one vault: stop the rMObsidian Server
before you connect the vault here. Its state is not brought over: this integration keeps its own from the first
sync. The tablet patch keeps working with a token made here.

## Removing

A copy on the reMarkable goes to the reMarkable's own trash; in the vault, to `reMarkable/Trash`, emptied after 30 days.
**Delete for good**, once agreed to, deletes instead. A note deleted in the vault is deleted for good on the reMarkable
and on this server, every form of it and everything written on it, with nothing in the trash or in **Archive**. When a
folder is switched off, a document of it with handwriting on it is not removed: it moves to `Obsidian/Archive`.
Switching a folder off removes its copies at once; anything that disappears is planned and carried out at the end of a
pass.

**Disconnect** stops the syncing and forgets the vault's keys. Notes and notebooks stay where they are; what was synced
is remembered, so connecting again carries on.
