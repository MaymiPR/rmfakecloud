# Changelog

User-facing changes per version, newest first. `## Unreleased` collects the next release. Under each version:
`### Highlights` (optional), then `### New`, `### Improved`, `### Fixed`, `### Known issues`, each only when it has
content. The history of the original project before this fork is in its
[CHANGELOG](https://github.com/ddvk/rmfakecloud/blob/master/CHANGELOG.md).

## Unreleased

### Highlights

The web app sets up and looks after a reMarkable: **Add a tablet** links and pairs it, and the tablet's page, in
folders, shows its state live, installs or updates the patches, the cloud proxy, triple-tap, Send to vault, the
rMPaprika app and the on-tablet converter, and repairs a client whose token is refused. **Tools** brings the tablet's
settings, backups on the server and its files; a Paper Pro's OS folder handles its system slots; **Over Tailscale**
reaches it at its Tailscale address; and a package manager installs Vellum's mods. Obsidian and Paprika run inside the server,
with no server of their own: notes and notebooks go both ways with a LiveSync vault, any PDF or notebook switches form
on the reMarkable, and Paprika's pantry, groceries and recipes (with cook mode, timers, scaling, add to groceries and
small edits) are in the rMPaprika app. A NAS share is a new source for Import files. The reMarkable's cloud settings
become a Home cloud page, and the server says when a new release is out.

Not yet run on a real tablet, only on a stand-in: the OS slot controls, putting a backup back, and Over Tailscale.
**Install anyway** is built and stays off until its put-back is proven on a tablet.

### New

- **More of the tablet's own tools** (dispatcher 52): **Stop** starts the interface without the mods until its next
  restart, **Rebuild** builds the hash table again (the tablet asks for its passcode), and **Choose** sets a PNG as
  the sleep screen (**Reset** brings the tablet's own back). Under **Tools**, **Re-enable** sets up the system
  partition mods again after an OS update, **Debug** shows 30 seconds of xovi's debug output, and **Uninstall**
  takes Vellum off, its mods kept or removed as chosen. Turning on **Over Tailscale** says when Tailscale SSH is off
  on the tablet.
- **The tablet's page in folder pages**: each folder (Cloud, Interface, OS, Tools, Manage) is a row with its state
  that opens a page of its own, as the integrations' settings do. Fonts and templates are fetched under **Users and
  server** only. **Cloud** has **Sync now** and
  **Reinstall patches**, and each integration's **Repair** under its own heading (Cloud connection, Obsidian,
  Paprika). **Interface** has the reMarkable UI and the mods, each with **Restart**. **Tools** adds **Check OS**:
  which of the tablet's mods work on another software version, before an update.
- **Settings** lists every setting by section with its value and a search; on or off is a switch, and a value
  changes in place. **Files** shows icons, dates and a path bar.
- **Automatic updates** is a switch that moves as soon as it is confirmed, and moves back with the reason when the
  tablet does not take it.
- **Load a backup** on the Backups row: a backup downloaded before is uploaded, checked by the rules of a backup the
  server makes, and listed to put back. It keeps the time in its file name.
- **A library held back** shows on the documents page: when a device sends a library with far fewer documents, the
  page asks **Take** or **Keep**, with the numbers, and **Take** asks once more before anything changes.
- **Settings** on a tablet's page, under **Tools**: the tablet's own settings, changed one at a time, or all put
  back from one of the copies kept before each change. Tokens, passwords and e-mail addresses stay hidden.
- **Backups** on a tablet's page, under **Tools**: its documents and settings kept on this server with one press,
  downloaded, or put back over what the tablet has. A put back arrives whole and is checked before anything
  changes, then swaps documents in one by one and keeps the copies it replaces on the tablet. Documents made since
  stay, and the settings come back as a copy under Settings. Dispatcher 31: Link again. Putting a backup back has
  not yet run on a real tablet.
- **Over Tailscale** on a tablet's page, under **Manage**: the link reaches the tablet at its Tailscale address, through a
  key-only SSH port of its own on the tablet's Tailscale address. Dispatcher 29: Link again. Not yet run on a real
  tablet.
- **Slots** in a Paper Pro's **OS** folder: the other system slot checked, the slot the next restart boots switched,
  and a reMarkable OS image installed into the other slot by the tablet's own updater. Each asks first and names
  what it does; none restarts the tablet. Dispatcher 28: Link again. Built and tested against a stand-in tablet
  only, not yet on a real one.
- **Files** on a tablet's page, under **Tools**: any folder browsed and any file downloaded; under `/home/root`,
  files uploaded, folders made, and files or empty folders renamed or deleted. Keys, passwords, Wi-Fi settings and
  the link's own files are kept back; a file that holds a cloud token downloads after a confirmation. Dispatcher
  30: Link again.
- **Package manager** under Integrations (admins): Vellum's mods and this server's own pieces for a linked tablet
  (the Home cloud pages and pairing, triple-tap, Send to vault, rMPaprika, Convert), in Discover, with filters for
  Installed, Home cloud and Vellum's categories, and Upgrades. Each is marked Not installed, Installed, Update
  available or Changed on the tablet. Several chosen install in one plan: Vellum's packages, what the pieces need,
  then the pieces, and the first mod offers triple-tap once.
  Install, Upgrade and Remove show what they bring or take with them first: dependencies, the newest version for the
  tablet's software and model, packages that exclude each other. The server reads Vellum's package list itself and
  uses it only when its signature checks out against Vellum's key, pinned in the server; a daily check (a switch) and
  Check now read it again, and nothing about the tablets is sent. It runs through the tablet link's Vellum actions (dispatcher 22: Link again).

- **NAS (SMB share)** integration: the reMarkable imports PDF and EPUB files from a folder of a NAS share under
  Import files, read only. The server speaks SMB 2 and 3 itself, so nothing is mounted; a NAS with only SMB1 is
  refused. **Test connection** says in a line what it found or why it cannot connect, the dot before its name says how
  the last test or use went, and the password stays on the server. Each reason says what to do: a wrong password,
  a guest refused, a locked account, a host that does not answer or refuses, a missing share or folder, and a server
  with only SMB1. Large folders list whole, nested folders open at any depth, and files of up to 256 MB import.
- **Convert on the reMarkable itself:** `rm-convert`, a program that runs on the tablet, makes a notebook of a PDF
  and a PDF of a notebook from the tablet's own files, with no server and no Wi-Fi. Its **Convert** entry takes a
  whole selection in one go, without a wait for a sync between documents. The replaced form is kept on the tablet
  and comes back with the next convert. Notes sent from an Obsidian vault and documents the server converted before
  stay the server's: the menu asks the server which those are ([usage/convert.md](docs/usage/convert.md)).
- **Convert** has an install row on the tablet's page (in **Interface**): it puts rm-convert on the tablet from this
  server's image and takes it off again with **Remove**, and says when the tablet's USB web interface is off.
- The tablet link can read and run Vellum, the tablet's package manager, for the package manager in the web ui: its
  state is read from Vellum's files, and add, remove and upgrade run one at a time under the link's guard.
- **Automatic updates switch** on the tablet's page (OS): **Turn off** sets `AutoUpdate=false` in the tablet's
  settings after keeping a copy, stops the update service and reads both back; **Turn on** undoes it. Only on the
  owner's own confirmed press. The interface restarts under the guard while the line changes (dispatcher 20), as it
  keeps its settings in memory: the tablet's own Settings then show the change. A switch turned on the tablet shows
  on the page at the next live read, from the update service, before the tablet writes its settings file.
- **Templates and fonts on the server** say **On the server** in green with how many there are, whether they were
  fetched from a tablet or added in the web ui; only **Outdated** or none asks for a fetch.
- **Paprika, small edits:** a recipe's notes, rating, favourite, pin, categories, times, or one ingredient line or
  step can be changed from the reMarkable; the server reads the recipe again first and saves it to Paprika.
- **Paprika, add to groceries:** a recipe's lines go onto a grocery list by aisle, marked with the recipe; those
  the pantry has in stock or the list has already start unticked.
- **Paprika, scale and convert:** a recipe can be asked for scaled and in US or metric units; the server scales
  and converts each ingredient line, and the servings, without changing the recipe in Paprika.
- **Paprika, cooking:** each recipe step comes with its durations and the ingredients it names, and timers started
  on the reMarkable are kept on the server (never sent to Paprika), so a restart loses none.
- **Paprika:** the server reads the account's recipes, categories and cookbooks for the rMPaprika app, read only.
  Only recipes that changed are fetched again. Photos are kept as small greyscale PNGs, and markup such as `<p>` is
  taken out of the text.
- **The tablet's page, redesigned:** a header line (name, model and software, the link's state), then the folders
  Cloud, Interface, Fonts and templates, OS and Manage. A closed folder says its worst row in a few words, and the
  browser remembers which are open. Every row is name, action, then state in one column, so all states line up.
  Every state is a word with its colour, the same on every page (green good, yellow an update or something to do,
  red missing, grey not known). Done rows step back to a quiet button.
- **Live status:** the tablet's page reads the tablet as it opens and every 15 seconds while it is in view;
  **Check link** became the link's state (**Linked**, **Not reachable**, **Link again**) with a small button to read
  now. The server reads a tablet at most every 20 seconds, backs off to 5 minutes while it does not answer, and logs
  a read only when the state changes. The Devices list and the install rows stay current too.
- **Hash table:** the tablet's page reads the software the hash table was built for and says **Matches**,
  **Rebuild** or **Missing** (dispatcher 18).
- **The tablet's page in groups:** Overview, Cloud, Interface, OS and Link. **Interface** says whether the mods run,
  with xovi's, qt-resource-rebuilder's (and the hash table's), AppLoad's and Vellum's versions; **OS** shows the boot
  slot, a waiting update and whether automatic updates are on. Both are read by **Check link** (dispatcher 17) and
  change nothing on the tablet.
- **Tested or not:** the link goes by the tablet's software version, not its model, and says **Tested** (3.29 today)
  or **Not tested**. Only the interface patches, Pair, Send to vault, the rMPaprika app and Convert depend on it: on
  another version they wait, with no button. Everything else runs on any version. The trial behind a later **Install
  anyway** (dispatcher 24: keep the files it replaces, restart under the guard, put them back when the interface does
  not run with them) is built and tested on the harness, and stays off until its put-back is proven on a tablet. Templates and fonts fetched from another software than
  the tablet's say "The tablet's OS changed: fetch again".
- **Install rows show updates:** every piece the tablet link installs (the patches, the cloud proxy, triple-tap,
  Send to vault, the rMPaprika app and the link itself) says **Not installed**, **Installed**, **Update available:
  old to new** or **Changed on the tablet**, with the one button it needs. A file changed by hand is replaced only
  with **Reinstall**, which asks first. A quiet dot on the tablet's row in Devices and on the integration's entry
  shows an update waiting.
- **Update check:** **Users and server**, **Updates** shows the running version, a newer release (or for the
  `latest` image a newer commit) with the two commands that install it on the host, and **Check for updates**; the
  sidebar has one quiet line while an update waits. It checks about once a day while **Check automatically** is on,
  reads only public pages of the repository, sends nothing about the server, and never updates by itself.
- **Devices, Other ways to connect:** pairing with a code (**Pair with a code**, before **Add a device**) and the
  setup script (**Set up from a computer**) are one quiet row under **Add a tablet** now, which opens a page with the
  two as rows that open below themselves, one at a time. Each shows its code or command with **Copy** above it; a
  code is made when its row opens, not when the page loads.
- **Send to vault on the Home cloud patch:** rMObsidian's menu entry is at commit `25641b3d`, which leaves
  **Archive to server** to this server's Home cloud patch, so the More menu shows one Archive. **Install Send to
  vault** asks for **Install patches** first when the tablet lacks this server's patch, and removes the two icons the
  older entry used (dispatcher 16). The manual setup downloads two files instead of four.
- **Home cloud stands alone:** the Home cloud page and **Archive to server** (for one held document or several) are
  this server's patch now, with their own settings in `/home/root/.config/homecloud/config.qml`, which the tablet
  link writes with the patches (dispatcher 15). Its token is the tablet's own and good for the page and Archive only;
  it stops working when the tablet is removed. A tablet set up only with the cloud gets the page and Archive with no
  Obsidian piece, and the page shows Obsidian and Paprika only when the server has them for the account. A menu
  entry of rMObsidian's from before keeps its own Archive, and the patch then hides its own.
- **Install from the integrations' pages:** the Obsidian page installs **Send to vault** (rMObsidian's menu entry)
  and the Paprika page the **rMPaprika app** on a linked tablet with one button, each with a new token, and shows the
  installed version. The files are downloaded at install time from their pinned commit or release and checked against
  their sha256. Linking the tablet again (dispatcher 12) adds the actions.
- **Install triple-tap:** a linked tablet's page installs
  [xovi-tripletap](https://github.com/rmitchellscott/xovi-tripletap) v1.1.1: pressing the power button three times
  brings the mods back. Its files are downloaded at install time from the pinned commit and checked against their
  sha256; nothing of it is in this repository. Linking the tablet again (dispatcher 11) adds the action.
- **Fetch fonts:** a linked tablet's page fetches the reMarkable's own fonts from the tablet's interface into the
  fonts folder, for typed text in PDFs; nothing on the tablet changes and the program is never kept. Linking a tablet
  again updates its dispatcher, which this needs.
- **Add a tablet:** **Devices** links a new tablet first, then **Pair** writes the patches, a pairing code and the
  cloud proxy's installer (a pinned release of ddvk/rmfakecloud-proxy, downloaded and checked against its sha256),
  then runs it after a question that says it changes system files and restarts the interface. The link becomes the
  paired device's. **Re-apply** runs the installer again after a software update.
- **Install patches:** a linked tablet's page installs this server's interface patches (the Home cloud page and
  pairing) through the link, then asks whether to restart the interface; the restart is refused while the interface
  fails by itself. Linking a tablet again updates its dispatcher, which these actions need.
- **Setup script:** `--plan` prints what it would change and changes nothing; `--yes` makes the changes under
  `/home/root` without asking and leaves the proxy's step for a run that asks. Both set up the cloud only.

- **Tablet link:** **Devices**, **Link** gives this server its own SSH key on a reMarkable, limited to the link's
  dispatcher, so the web ui can run fixed actions on the tablet. The tablet's host key is pinned at first contact,
  the root password is used once and never kept, writes stay under `/home/root/`, and **Unlink** takes the key off
  again. Without the password, one command to paste does the same
  ([remarkable/tablet-link.md](docs/remarkable/tablet-link.md)).
- **Fetch templates:** a linked tablet's row in **Devices** fetches the tablet's page templates into the server's
  templates folder, after saying what it reads; nothing on the tablet changes.
- **Devices:** **Add a tablet** shows the commands that set a reMarkable up from a computer with this server's setup
  script, which asks before each change: the reMarkable patches, the cloud proxy's hosts entries and certificate,
  and the pairing code. **Repair after update** runs the proxy step again after a software update.
- **Obsidian:** **Convert to notebook** and **Convert to PDF** in the reMarkable's menu switch any PDF or notebook,
  not only notes from the vault. A PDF becomes a notebook with each page's text typed and its handwriting in a layer,
  and comes back as the original PDF with the old and new handwriting; a notebook becomes a PDF with its strokes
  still strokes. The form not on the reMarkable is kept on the server, so nothing is lost. The menu entry is
  rMObsidian's at 7e2981f, with the labels **Convert to PDF**, **Convert to notebook**, **Send to vault as PDF**,
  **Send to vault as PNG** and **Archive to server**; it starts the reMarkable's sync before it asks for a switch,
  and `config.qml` no longer holds `everyDocument`. With several documents selected, the entries take all of them,
  one after the other, and one notice at the end counts them and gives the reason for any that did not go; the
  convert entries show when every selected document is of one kind. A convert that fails after the server agreed
  shows its reason as a notice.
- **Paprika:** the tablet's setup script offers rMPaprika's sidebar entry, which opens the app from **Paprika** in the
  reMarkable's sidebar without AppLoad. The server fetches the sidebar package of the rMPaprika release it is made
  for; with a release that has none, nothing changes.
- **reMarkable:** `tablet/pairing-3.29.qmd` pairs the reMarkable with a code from
  `/home/root/.config/homecloud/pair-code` when it shows **Pair your device**, so no code is typed.
- **Obsidian:** `GET /api/v1/status` tells a patch on the reMarkable that the server answers, its version and the
  commit it was built from, and, with the menu's token, whether the Obsidian sync is paused, how LiveSync stands, how
  long ago its last good pass finished and the database's LiveSync generation, and how the account's Paprika sync
  stands; `POST /obsidian/api/pause` turns **Pause everything** on or off from the reMarkable.
- **Obsidian:** **Show the vault under Import files**, in the Obsidian settings and on once a vault is connected,
  lists the linked vault under **Import files** on the reMarkable: its folders and PDF and EPUB files, end-to-end encrypted vaults included, without
  `.obsidian/`, `.trash/` or other dot folders. What the reMarkable saves to it goes into `Inbox/reMarkable/`, never
  over a file there.

- **reMarkable:** `tablet/homecloud-3.29.qmd` makes the reMarkable's cloud settings a Home cloud page: its own sync
  panel titled **Home cloud** with **Sync now** and the server's line (online, with the version and the commit), then
  **Obsidian sync** with how LiveSync stands and when it last synced, and its switch, and **Paprika sync** with how
  the Paprika sync stands. The patch stops its timer and aborts its requests when the page is torn down.
- **Obsidian:** "Send by email" on the reMarkable puts the PDF it draws itself into the vault. An email to the vault
  address (`obsidian@vault.invalid`, or `RM_VAULT_EMAIL`) is written into `Inbox/reMarkable/` of the linked vault
  instead of being mailed. The reMarkable is offered "Send by
  email" when SMTP is set up or the account has a vault linked. The log names the fields of each email the
  reMarkable sends, without what is in them.
- **Obsidian:** the menu entry's `config.qml` carries the vault address (`vaultAddress`), for rMObsidian's "Send to
  vault". A file sent to the vault with no name of its own is named after the email's subject, else
  `reMarkable <date time>`, with the extension its type says.
- **Integrations:** the log names the fields and data keys of every page shared to a messaging integration, says which integrations the reMarkable was shown, and names any
  `/integrations/` request the server does not serve.

- **Fonts:** the data folder has a `fonts` folder beside `templates`, where the server's owner may place their own
  copies of the reMarkable's fonts; typed text in PDFs is then set in them instead of the free fonts. The log names
  the folder and how many faces it found. Without the folder, the usual case, the free fonts are used and nothing
  more is logged.
- **Fonts tab:** **Users and server**, **Fonts**, beside **Page templates**, lists the owner's font files with the
  face each one sets, adds files (chosen or dropped) and removes them. A font that is none of the faces typed text
  uses is refused and named. The next PDF is set in the new fonts, without a restart.
- **Obsidian:** the note says when the text under handwriting has changed a lot. Handwriting stays on its page of
  the PDF when the note is edited; when fewer than half of that page's words are the ones it was written over, the
  page's line in the **Handwriting** section says so.
- **Obsidian:** **Edit as notebook** brings what is written on the note's PDF into the notebook, as strokes: one
  page after the text for each PDF page that was written on, in a layer named **From the PDF, page N**. **Back to
  PDF** puts them back onto their PDF page with what was erased or added there, and leaves those pages out of the
  PDF. Before, the PDF's handwriting was shown in the note and waited on the server until **Back to PDF**.
- **Obsidian:** a vault that still has ink notes and note folders from before the Handwriting section can be folded
  into one note per note. The Obsidian page says so, lists what would change, and folds on one button: each note's
  earlier handwriting is shown in the note, the note moves back out of its folder, and the ink notes and their
  drawings leave the vault. What leaves is saved on the server first as one zip, offered under **Advanced**.
- `LISTEN_ADDRESS` sets the address the HTTP and MQTT listeners bind (default `0.0.0.0`, as before). The end to
  end and parity runs and the screenshot script bind `127.0.0.1`, so a check run does not open ports to the network.
- **Create your account:** a server with no account opens on a page that makes the first one, its administrator,
  with the password asked twice and an optional email address, in place of a sign-in page that made it unannounced.
- **Obsidian:** an Obsidian vault synced by Self-hosted LiveSync is kept in step with the reMarkable, as rMObsidian
  does it, without a server of its own. Connect it under **Integrations** with LiveSync's setup URI; its row there
  opens every setting, laid out like the plugin's. Notes of the folders you choose arrive on the reMarkable as PDFs,
  notebooks come back as notes with page images, text typed in a page note goes onto the reMarkable page, a sent note can be edited on the
  reMarkable as a notebook, and handwriting comes back as an ink note. The rMObsidian plugin's settings and status
  files stay in use, and the rMObsidian tablet patch's menu switch works with a token made here
  ([usage/obsidian.md](docs/usage/obsidian.md)).

- **Paprika:** the pantry and grocery lists of a Paprika 4 account are on the reMarkable, in the rMPaprika app, as the
  rMPaprika Server does it, without a server of its own. Connect it under **Integrations** with the Paprika login; its
  row there opens a page with how the sync is doing, the app's `config.qml` with a token made for it, and how often
  Paprika is asked. Ticks go both ways, an item typed in the app goes onto a grocery list or into the pantry, filed
  under its aisle, and taps not sent yet survive a restart ([usage/paprika.md](docs/usage/paprika.md)). An image built
  from `main` before this also read items written with the pen and kept the lists as a document named
  `Pantry and groceries` in the library: both are removed. A document made then is no longer updated and its pen
  marks are no longer read; it stays in the library (folder `Kitchen` unless set otherwise) until you delete it.
  Lines that waited under **Check these** are dropped.

- **Obsidian archive:** a sent note's copy, a notebook, or any document held on the reMarkable (with rMObsidian's menu
  entry) goes to this server's Archive from the Obsidian settings, the rMObsidian plugin or the reMarkable's **More**
  menu; the note stays in the vault and no longer syncs.

### Improved

- **Backups:** **Back up now** and **Put back** show their step and a progress bar of the bytes moved, and either
  one can be cancelled until the tablet has the whole backup.
- **Package manager:** each plan reads Vellum's package list again, and a list older than the one read before is
  not taken.
- **Behind a proxy:** with `RM_TRUST_PROXY` on and no `RM_TRUSTED_PROXIES`, only a proxy on this machine is trusted;
  the server says so at start and names the address to add at the first forwarded request from another one.
- **The image:** the server runs as its own user (65532) on a pinned base image, with a health check
  (`rmfakecloud-rs health`); the Compose example adds a read-only system, no capabilities, limits, log rotation and a
  version in place of `latest`. The data folder is 0700 and the database 0600. **An installation whose `data` folder
  belongs to root needs `sudo chown -R 65532:65532 data` once** (docs/INSTALL.md); the server says so when it stops.
- **Database:** the server is built with rusqlite 0.44, which bundles SQLite 3.55.0.
- **Updates** is a tab of its own under **Users and server**, before **Server log**, in place of the box above the
  tabs. The sidebar's **Update available** line opens it, and the address keeps the tab through a reload.
- **Fonts and templates** is one tab under **Users and server**: they serve every tablet and account, so they are
  fetched there from a linked tablet (chosen when several are linked) or added by hand, in place of the two tabs
  **Page templates** and **Fonts**.
- **Integrations:** every row opens with a click, as Obsidian's and Paprika's do, and shows its settings with
  **Remove** inside, in place of the **Edit** and **Remove** buttons on the row.
- **Client addresses behind a proxy:** a forwarded address is taken only from a trusted proxy (`RM_TRUSTED_PROXIES`,
  by default this machine only), as the rightmost address that is not a proxy. The example
  settings leave `RM_TRUST_PROXY` off, and `OPEN_REGISTRATION` is judged by the connection.
- **Web ui requests:** a change sent with the sign-in cookie is taken only from the web ui's own page, every answer
  says not to be framed or sniffed, and the page carries a content security policy. Package actions on a tablet run
  only as the press confirmed on its page.

- Linking a tablet: the root password is used over USB only; over Wi-Fi the link is made with the command, which
  holds a one-time code the tablet must give back before its key is trusted. **Manage** shows the tablet's key
  fingerprint.

- **The signing key:** the server does not start when `JWT_SECRET_KEY` is the example's `CHANGE_ME` or shorter than
  32 bytes, and says how to make one; the Helm chart needs a key too. Without `JWT_SECRET_KEY`, the server makes a key
  once and keeps it in `jwt.key` in the data folder, and never writes it to the log. A server that ran without the
  key signs everybody out once more after this update, then keeps its logins across restarts.
- **The first account** is created with a one-time setup code that the server writes to its log at the start, and
  the Compose example publishes port 3000 on the machine itself only, for a reverse proxy beside it.

- **Device page:** Status first, then Model and Device id side by side; the Paired row is gone.
- **Page templates:** one line points to **Fetch templates** on a linked tablet's page instead of a command; the
  command stays in [INSTALL.md](docs/INSTALL.md#page-templates).

- **Devices:** a reMarkable is named by its model, as "reMarkable Paper Pro Move": from the board the tablet link
  reads on it, or else from its serial's prefix; "reMarkable" when neither tells. A tablet linked before this tells
  its board once it is linked again; its serial names it before that. The link's command view has **Back** and **Copy** above the command.

- **Devices:** each device is one row, its dot and its name, that opens its own page: its status, model, pairing
  date and id, **Rename** and **Unpair**, and for an admin the tablet link (**Link**; once linked **Check link**,
  **Fetch templates** and **Unlink**). The link dialog asks for the address, then the password; **Use a command
  instead** shows the command to run on the tablet, which also shows when the password is refused.

- **Dropdowns and tooltips:** the web ui draws its own, styled as its menus, in place of the browser's: the kind of
  an integration and whom to share with are chosen in the app's own dropdown (arrows, Enter, Escape and a letter
  work as in a browser's), and dates, dots and icon buttons show their words in the app's own tooltip.

- **Devices:** the paired devices come first, each with a status dot before its name; below them **Add a device**
  with the pairing code, and **Add a tablet from a computer** folded away. The dot is green while the device is
  connected (its notification socket is open, as a tablet keeps it while awake) or used the sync api in the last
  15 minutes; its tooltip says which, and when it was paired. A device's last activity is now recorded on its sync
  requests (at most once a minute), not only when it renews its token every few hours.
- **Integrations:** the kind of a new integration is chosen in a dropdown.
- **Paprika settings:** the login is in one box named **Settings**; **The app on the reMarkable** and **Advanced**
  are folder rows that each open a page.
- **My files:** a folder shows how many files it holds, at any depth ("12 files", or "Empty"), and their size, in
  two columns, **Files** and **Size**, that each sort the list. The three-dot button of a row is larger, with dots that read as dots.
- **Sidebar:** the server's dot, then the version; below them the image's channel and build date on one line that
  does not wrap. The tablet's dot beside the version is gone: **Devices** shows each device's status.
- The pages' texts are shorter: what to do, and at most a short why.
- **Obsidian:** a notebook sent to the vault as PNG pages in one email is one note in `Inbox/reMarkable/` that
  shows its pages in order with a gap between them, instead of one file per page. The images of every such note go into one folder,
  `Inbox/reMarkable/attachments/`, which the reMarkable's Import files does not list. A single image and a PDF
  arrive as before.
- **Pens:** ink in PDFs and in the vault's page images takes its colours from the tablet's own palette: red, green,
  pink, cyan, purple and the yellows change, pale blue, orange and light grey are no longer black, and a highlighter
  in colour 8 lies over the page at a quarter strength. The pens keep the look of the tablet's PDF export, each solid
  (rmapi-rs). `docs/INSTALL.md` says how to get your own copies of the reMarkable's fonts.
- **Obsidian:** a note's PDF is set in the same faces as its notebook form: the owner's reMarkable Sans and Serif
  Small from the `fonts` folder when it has them, else the free fonts. Code stays in Courier.
- **Log:** every sync push says what it was sent for (the web ui, Obsidian, a share, another device's sync) and
  which devices it reached, and each of those devices' next request for the root hash is logged with how many
  seconds after the push it came, or as missing after ten minutes. This shows whether a reMarkable acts on the push.
- **Obsidian:** an earlier PDF of a note is kept only while it holds a page file that is not byte for byte on the
  PDF that followed it. Before, every PDF that was written on stayed under **Versions**, one more with each edit
  of the note. The first pass after the update drops the ones already kept that hold nothing of their own.
- **PDF export and Obsidian:** the rmapi library places ink at 227 units an inch, as measured on a reMarkable, so
  ink on a PDF page lands where the tablet shows it (it was 0.4% off). Pens, templates and typed text are drawn as
  the reMarkable's own PDF export draws them: the highlighter at full strength, the mechanical pencil a grain
  lighter, and typed text in IBM Plex Sans and Noto Serif, so the PDFs of Obsidian notes change look. Handwriting
  search sends MyScript the same resolution.
- **Obsidian:** the vault's changes are read without the files' pieces: the server asks which files changed and
  fetches those files' documents, not every chunk a device wrote. Drawing a PDF or a page's image no longer holds
  up the other requests the server is answering. At debug level each pass ends with
  `pass N: wrote K files, B bytes` for the server's own state files; a pass that found nothing changed writes 0.
- **Sync:** a blob the reMarkable downloads is read once instead of twice: its crc32c is kept when it is written
  (in the user's `.crc32c`) and computed once for a blob from before. An upload whose content does not match the
  crc32c in its `x-goog-hash` header is refused with `400`, as the cloud does, instead of being stored damaged.
- **Build:** lopdf 0.48, the version rmapi uses, so the server builds one PDF library instead of two.
- **Server:** the library listing the web ui, search and Obsidian read is kept in memory instead of being read and
  parsed from `.tree` on every request; the file is read again only when it changed on disk.
- **Obsidian:** a pass that finds nothing changed reads no file of the vault. Before, every pass read and hashed
  every sent note, read every page note of every notebook, and read the settings file. What was worked out from a
  file is kept per revision of it, in memory.
- **Build:** a checkout without a built web ui no longer compiles the server again on every cargo call: the build
  makes an empty `ui/dist`.
- **Web ui:** the binary no longer carries an unused 1.9 MB copy of pdf.js's worker (`/pdf.worker.js`); the reader
  takes the worker bundled under `/assets/`.
- **Obsidian:** notebooks made on the reMarkable have their records in the server's note records too
  (`users/<name>/notes/records.json`), beside the sent notes'. They are moved from the Obsidian state once, at the
  first start, and the state as it was is kept beside it.
- **Obsidian:** the server writes its state and its note records only when they changed. Before, both files were
  written whole after every note of every pass, which on an SD card is steady wear with nothing to save.
- **Obsidian settings:** one box named **Settings** holds **Pause everything**, the folders and **Show the vault
  under Import files**; **Notes and notebooks**, **Removing**, **Switch notes on the reMarkable** and **Advanced**
  are folder rows that each open a page. The old address `/integrations/obsidian/vault` opens **Advanced**.
- **Integrations:** the Obsidian and Paprika pages fold nothing: the setup guide and Advanced are titled groups like
  the others, the guide after the everyday settings and Advanced last, and the text behind each **More** is cut to
  the line under its setting. A finished guide is one line whose **Steps** open in a dialog, as do **Recent
  activity** and the lists behind an alert.
- **Integrations:** no setting uses a dropdown any more. Short choices (Obsidian's text size, Paprika's paces) are
  one segmented control beside the setting; longer ones (what happens when a note changes in both places, when a
  synced copy is deleted, how things are removed) are radio rows below it; **Add integration** shows every kind at
  once.
- **PDF export:** the rmapi library draws v6 pens more like the reMarkable does and places ink on a PDF page at 227
  units an inch. New notebook pages are its blank page, byte for byte the Paper Pro Move's.
- **Integrations:** how an integration is doing is one dot before its name, in the list and on its page: filled when
  it is on, a ring when paused, a square when it needs a look, a dashed ring while it starts or is not connected. Its
  words are in the dot's tooltip, and "Running" is no longer written out. The setup guides of Obsidian and Paprika
  say once to open a terminal in the folder the downloaded files are in, and show only the commands. On the Obsidian
  page the menu guide comes right after **Pause everything**.
- **Sidebar:** the block with the tablet's name and "Synced ... ago" is now a dot before the version: filled when the
  tablet synced in the last 15 minutes. Its tooltip names the tablet and the exact time; it opens **Devices**.
- **Obsidian:** what is written on a note's PDF stays on the PDF. When the note changes, and at **Back to PDF**
  after **Edit as notebook**, the new PDF gets the handwriting of the one before, each page's on the page of the
  same number. Before, the new PDF was blank and the one written on left the reMarkable. Handwriting whose page the
  new PDF does not have stays in the note under **Earlier PDF**, and its PDF stays with the note on the server.
- **Obsidian:** the form of a note that a switch takes off the reMarkable (the notebook on **Back to PDF**, a PDF
  written on at **Edit as notebook**) is kept with the note on the server, and no longer shows up as a document of
  the same name on the **Archive** page. **Edit as notebook** brings the same notebook back with its handwriting
  also when the note was edited in Obsidian meanwhile; the edit is typed into it. Before, such a note got a new
  notebook and the one written in stayed in the archive. What is kept goes to **Archive** when its note is deleted
  or no longer sent.
- **Obsidian:** handwriting on a sent note is shown in that same note, in a **Handwriting** section at its end, in
  place of a separate ink note. The note keeps its name and its place: no folder is made for it, and a switch makes
  no dated ink notes. The section shows a notebook's pages as images and a PDF's as pages of the PDF with the
  handwriting on it, from one folder per note under `reMarkable/Ink/`. It is the server's: it is not sent to the
  reMarkable or taken for an edit, deleting it deletes no handwriting, and after a switch it shows the handwriting
  of both forms. Ink notes and note folders made before stay as they are.
- **Obsidian:** the notes sent to the reMarkable are kept as note records of the server (`notes/records.json` in
  the user's folder), one for each note, in place of a list inside the integration's state. A server that starts
  with the older state moves its notes over once and keeps the state file as it was beside the new one. Nothing
  changes in the vault or on the reMarkable.
- **Paprika page:** the page is shorter and says first how the sync with Paprika is doing. Putting the app on the
  reMarkable is a guide in four steps that offers the app from the rMPaprika release this server is made for and
  `config.qml` with its token, gives one block of commands for both, marks what is done and closes itself once the
  app has asked. The login follows; how often Paprika is asked, the monitor's address and **Disconnect** are under
  **Advanced**. A setting says itself in one line and **More** opens the rest.
- **Obsidian settings:** the page is shorter and says first how the sync is doing and what it last did. A setting
  says itself in one line and **More** opens the rest. The reMarkable's menu entries are a guide in three steps
  that marks what is done and closes itself once the reMarkable has used an entry; **Download the files** fetches
  `config.qml`, the two icons and `rmobsidian-3.29.qmd` together, the menu entry at the version this server is made
  for. The conflict setting, the database, the monitor's address and **Disconnect** are under
  **Advanced**.
- **Obsidian:** the log tells which request made which change. Every document the integration makes, moves,
  archives, trashes or deletes is a line with its id, and each line names the sync pass or the request it belongs
  to (the reMarkable's menu, the web app or the plugin), which is logged as it comes in and as it is answered. These
  lines are written with `LOGLEVEL=warn` too, and never hold a token, a key or what a note says
  ([the log](docs/usage/obsidian.md#the-log)).
- **Obsidian:** the Switching page says whether a `config.qml` was made and when the reMarkable's menu last asked
  the server, and asks before making a new file, since the one on the reMarkable then stops working; before, the
  button made a new one without a word after the page was opened again.

- The sidebar shows which server version runs, and for a `latest` image the date it was built (the commit in the
  tooltip), so one `latest` can be told from the next.
- **My files:** folders stand out from files: a tinted folder, the name in bold and an arrow showing it opens.
- **Sync:** a new folder, an upload, a rename, a move or a delete in the web ui, and every change Obsidian makes, is
  committed through the rmapi library, the one the rmapi command line uses, so the server and rmapi change a library the same way; the root keeps the schema the reMarkable wrote.
- Typed text in PDFs is drawn with the Noto Sans and EB Garamond fonts the rmapi library ships, the same files as
  before; the server no longer keeps its own copy.
- **PDF export:** a downloaded document, Obsidian's **Back to PDF** and the ink PDFs under `reMarkable/Ink` are drawn
  by the rmapi library. A PDF's pages come in the order the reMarkable shows them: pages added on the reMarkable are
  in it as sheets with their template, and deleted pages are left out. Ink on a PDF page is centred on the page
  (about 18 points further left on A4 than before). A notebook without ink downloads as its blank sheets instead of
  failing.

### Removed

- **Obsidian:** the integration kinds **Obsidian vault inbox** and **Obsidian vault files**. Send to vault does the
  inbox's job, and the vault under Import files is a switch in the Obsidian settings. An account's vault inbox is
  taken off when the server starts; a page the reMarkable still sends there before it next fetches its list is
  answered 404. A vault files integration stays and is the switch.
- **Obsidian:** **Sent notes** and **Versions** in the settings, and the vault address with its copy button: sending
  and switching happen on the reMarkable and in Obsidian's menu, and Send to vault needs no setup.
- **Obsidian:** **Bring over rMObsidian's state** is gone from Advanced, with the server's route for it.
- **Repository:** the Go reference's unused parts: `cmd/testclient`, the Go unit tests under `internal/` and
  `scripts/device/automagic.sh`. Nothing ran them; the Go server the parity check builds is unchanged.

### Fixed

- **Put back** no longer hangs when the tablet refuses it: the server reads the tablet's answer while it sends, so
  the page shows the tablet's reason and the tablet is free again. A transfer that stops for two minutes ends with
  an error, and the next backup or put back clears what an interrupted one left on the server.
- **Put back**, OS install and Files no longer see a full tablet when its `df` puts the device name on a line of its
  own, and a size of more than 12 digits is refused before any arithmetic (dispatcher 51: Link again).
- The tablet's page knows rmfakecloud-proxy-rs and xovi-tripletap-rs: it shows them installed at their own version,
  with no Update, and the Go proxy and the shell triple-tap are never installed over them (dispatcher 49).
- The tablet link refuses a word of a command that is not plain, an extra word and an unknown action before it does
  anything (dispatcher 46).

- Linking with the password believes a proxy's word that the page came over HTTPS only from a proxy listed in
  `RM_TRUSTED_PROXIES`.

- **Unlink** and linking leave the tablet's `authorized_keys` as it was when the other keys cannot be written whole,
  for example on a full `/home`, instead of replacing it with a shorter file.

- **Link again** works over Wi-Fi with no password: the server uses the link's own key and sends the tablet its newer
  link software over it. Link software older than this needs the command once. The root password is used only on a
  server cabled to the tablet over USB, and the command is offered otherwise. An OS image is asked for a second
  time when the tablet's running version cannot be read.

- **Back up now** takes a tablet whose documents have a path over 100 characters: the tablet's tar writes it as a
  long-name entry, which the server now reads, checks like any other name and sends back on a put back.

- **Obsidian** keeps a note's document when the note is renamed or moved in the vault: the document on the
  reMarkable takes the new name or folder with everything written on it, instead of being deleted and sent anew. A
  note deleted in the vault no longer deletes its document for good: a notebook or a document written on goes to
  `Obsidian/Archive`, another to the reMarkable's trash (or is deleted when **Delete for good** is chosen), and
  what the server kept of the note goes to **Archive**.
- **Obsidian** waits for the vault's settings file after a start. A start that could not read the file took every
  folder for switched off, and took the sent notes off the reMarkable and the imported notebooks' notes out of the
  vault. Now nothing is sent, brought in or removed until the file is read, and switching a folder off with more
  than five notes or notebooks waits for **Allow these removals** like any other removal.
- An OS image older than the running software is installed only after its own confirmation, Boot slot next names
  an older slot, and the install's confirmation says what to set up again after the restart.
- A put back that was cut off is finished before the interface starts again, and the Backups row says so with
  **Finish it** until it is. Dispatcher 42: Link again.
- A change of settings is judged by the interface alone, a stale lock is taken over in one step, a cut-off trial is
  put back only under the lock, and Files keeps a process's open files back. Dispatcher 41: Link again.
- Wi-Fi passwords stay on the tablet: a backup leaves its Wi-Fi networks out, and Files keeps `xochitl.conf` back.
  Dispatcher 40: Link again.
- An OS image is sent only when it is signed and its own board's section lists the tablet's revision, and a cut-off
  install leaves no image behind. Dispatcher 39: Link again.
- Boot slot next checks that the slot still holds the version and boot partition it had when it was last seen
  working, reads the bootloader header with the tablet's own tools, and is offered on the Paper Pro Move only.
  Dispatcher 38: Link again.
- A put back swaps whole documents, with a journal that finishes a swap cut off by a flat battery, and keeps what
  each one replaced for 30 days, to **Take back** from the Backups list. Dispatcher 37: Link again.
- Files asks before an upload replaces a file, checks the tablet has room and that the upload arrived whole, and
  leaves the settings folder to Settings. A settings change the interface does not run with is put back, and
  putting back a copy keeps the current tokens and Wi-Fi networks. Dispatcher 36: Link again.
- An OS image is read on the server before it is sent: its sw-description must give the version its name says
  and fit the tablet's hardware. Dispatcher 35: Link again.
- Settings hide every Wi-Fi network key and any typed Qt value, Files keeps back `*.pem` and the kernel's and
  firmware's memory, and a backup download asks first, as it holds the cloud token. Dispatcher 34: Link again.
- A tablet action cut off by a dropped link or a signal starts the interface again when it had stopped it, and only
  one action that writes runs on the tablet at a time, whichever server sends it. Dispatcher 33: Link again.
- The tablet's page checks each client's `config.qml` against the token the server keeps: **Connected**, or **Token
  refused** with a one-click **Repair** that writes it again, restarts the interface and checks it. Installed clients
  keep a quiet **Reinstall**, and disconnecting Paprika or Obsidian no longer refuses the tablet's token when it
  connects again.
- The tablet's page reads the tablet as it opens, so a change made on the tablet (automatic updates switched off,
  for one) shows without **Check link**.
- In **Set up from a computer**, the tablet's address comes before the commands that use it.
- rMPaprika 1.0.0-rc.1 has no sidebar package: the server no longer asks for one at every start and warns of a
  404, and the install row says the app needs AppLoad. The pin check fails when a release's sidebar package and the
  server disagree.
- **A restart through the link rebooted the tablet:** the interface sometimes crashes on its way out, and its
  unit then reboots the tablet. While the link stops and starts it, the dispatcher (version 13) masks the units that
  reboot it in memory and unmasks them once it runs again; a crash on the way out is said, and the interface is
  started as usual. One action runs on a tablet at a time, the link's buttons wait while one runs, and a tablet that
  restarts in the middle of an action is said so and checked again once it is back. Masks a killed run left behind
  are cleared by the next call (dispatcher 14). Linking the tablet again adds it.
- **Fetch templates:** dispatcher versions 3 to 9 listed no templates, since the dispatcher turned off globbing before
  `*.template`; version 10 lists them again, and Fetch templates asks an older one to link again.
- **No wait between restarts:** the dispatcher (version 10) resets the interface's start limit before each start it
  causes, so Pair, Re-apply and Restart run as often as asked; an interface that fails by itself is left alone and
  the action says to restart the tablet.
- **Add a tablet as steps:** Link, Pair, On the tablet; the dialog waits for the tablet and ends with "The tablet is
  paired". **Pair** on a tablet's page opens the same steps, and the page shows the step left after a reload too.
  Pair asked again while its code works writes a new code without a restart.
  Once the tablet pairs, all three steps are ticked and the dialog says so, also for a tablet that was linked
  before, whose new link takes the place of the old one.
  The steps are numbered dots on one line, the finished ones ticked; the dialog shows one step at a time, with one
  button, and waits for the tablet with a spinner and one line.
- **Empty patches:** Install patches and Pair wrote both patches as empty files, since the tablet's BusyBox `head`
  has no `-c`. The dispatcher (version 7) now reads a file with `dd` and keeps it only when its sha256 is the one the
  server sent, leaving the file before in place; Pair stops before any restart when a file did not arrive whole, and
  says so when the tablet has not paired within 5 minutes. Linking the tablet again updates the dispatcher.
- **Pair on a tablet unpaired only here:** such a tablet still holds its device token and shows as connected; Pair
  now says so and to disconnect on the tablet first. The token itself never leaves the tablet.
- **Pair after a restart:** the tablet's interface starts again through xovi, so its mods load (also after the cloud
  proxy's installer), and the result says when they did not; an action counts the starts it makes before it runs.
  Linking a tablet again updates its dispatcher, which this needs.
- **Add a tablet:** the dialog keeps one link while the page around it refreshes, so **Pair** goes to the tablet just
  linked.
- **Text fields:** since the own dropdown came in, text fields, password fields and search boxes lost their style and
  showed the browser's; they look as the dropdown again, in the light and the dark theme.

- **Tablet link:** a reMarkable says whether it is locked before its SSH greeting (`unlocked`, then
  `SSH-2.0-dropbear_...`), as RFC 4253 allows; the link took that first line for another SSH server and refused the
  tablet. It now reads past such lines (up to 20 lines or 4 KB) and judges the greeting. A locked tablet that
  refuses SSH is told apart: "unlock it first".

- **Switch:** a convert no longer fails with "already exists" when an earlier switch left a copy of the form it brings
  back on the reMarkable: that copy, the same document, takes the kept form's place. A held switch's outcome is kept
  by the `request` its answer carries, and `GET /obsidian/api/switch/<request>` tells the menu whether it was done or
  failed and why. The log says how long after a root request a device starts writing.
- **Switch:** a switch from the reMarkable's menu with nothing left to send finishes in a few seconds instead of
  waiting 20: a reMarkable that asked for the root hash and wrote nothing for 2 seconds has synced, a sync that
  ended up to 3 seconds before the request counts, and the switch starts as soon as it is due. Nothing is converted
  while the reMarkable is writing.
- **reMarkable:** the Home cloud page's Obsidian line no longer shows the database generation.
- **Integrations:** a storage integration the reMarkable still lists after it was removed on the server answers 404
  instead of 500, and the log says what the reMarkable asked for and which storage integrations the account has.
- **Switch:** Back to PDF works on a notebook whose strokes are grouped inside their layer, as software 3.29 writes
  them: their handwriting comes off the pages whole (rmapi-rs 9c3f07b). A switch that still cannot be done changes
  nothing: it is refused when the menu asks, with the reason, and no longer brings the kept PDF back beside the
  notebook. A refused switch answers 422 with its reason instead of 404, which the menu showed as "Not a note sent
  from Obsidian".
- **Documents:** a document the server holds only as its `.metadata` lists as empty, says why when opened, and is
  logged with what its index holds.
- **Obsidian:** a highlighter stroke in the tablet's laid-over colour (id 8) is drawn at a quarter strength in the
  vault's page images, not solid black; a test fails when the exporter uses a graphics state the page images do not
  know.
- **Handwriting:** a highlight in the tablet's yellow is drawn yellow in exported PDFs and the vault's drawings, not as
  a black or grey bar (rmapi-rs b8f85e6).
- **Obsidian:** the vault's `Inbox` folder, where the reMarkable's own sends land, is no longer offered under **Send to
  reMarkable**, and its notes are not sent even when it was chosen before.
- **Web app:** a green dot before the version says the server is up, asked again every 30 seconds, and turns red
  when it stops answering. The dot of the tablet's last sync follows the version.
- **Obsidian:** the page no longer offers **Fold into one note each**, which showed with nothing to fold. The fold
  was a one-time move of the layout before the **Handwriting** section, and it is removed with its endpoints and its
  download.
- **Obsidian:** a note deleted in Obsidian is deleted for good: its document in every form the reMarkable holds, and
  every form kept on this server. Nothing goes to the reMarkable's trash or to **Archive**.
- **Switch:** **Edit as notebook** and **Back to PDF** from the reMarkable's menu wait for the reMarkable's sync
  that follows the tap, at most 20 seconds, so strokes written and text typed just before the tap are in the new
  form. A tap on an older form of a note, still shown by a reMarkable that has not synced, is answered and no longer
  makes a document of its own.
- **Switch:** the text of a PDF made from a notebook reads back line for line, with its empty lines, so a notebook
  made from it again types the lines as they were instead of one long line.
- **Switch:** a reMarkable that had not synced since a switch sent back the form it replaced, which then stayed
  beside the new one under the same name. The server now takes it off again at its next pass, keeping what it holds
  as an earlier version of the note (or of the switched document), so nothing written on it is lost. One sent back as
  its name only, without its file, is removed.
- **Documents:** a PDF or ebook the server has only the name and settings of is listed as empty, not as a PDF, and
  asking for it says so instead of answering with an error.
- **PDFs:** ink on a PDF page turned by `/Rotate` (90, 180 or 270) or cut by a `CropBox` lands where the tablet
  showed it, in an annotated export and in a PDF switched to a notebook and back; it was drawn as if the page were
  upright and uncropped (rmapi-rs).
- **Obsidian:** **Download the files** fetches rMObsidian's menu entry at the commit with **Send to vault** and the
  switch on every document, which the config.qml it writes asks for; it fetched an older one. CI checks the entry's
  sha256 and that it reads every property config.qml holds.
- **Add a tablet:** the setup script offered `STORAGE_URL` as the cloud proxy's address, which at its default
  (`https://local.appspot.com`) is a name the proxy answers for itself, so taking it cut the reMarkable off from the
  server. It now offers the address the web ui was opened at, or `STORAGE_URL`, only when that is not one of
  reMarkable's cloud names, refuses such a name typed or given with `--upstream`, and runs Vellum's `mount-restore`
  after the proxy's installer, under the same `y`, where it is installed.
- **Obsidian:** a fold does exactly what was shown. **Show what would change** lists every drawing taken out by
  path, the drawings that move with a note and the notes whose section is written again, with a token for that
  plan; **Fold into one note each** sends the token, and the server folds nothing when the plan it finds differs.
- **Image:** the image builds again. Its build stage did not copy `tablet/`, whose setup script and patches the
  server takes in when it compiles; a check in CI now compiles the server from what the Dockerfile copies.
- **Web ui:** a folder made at the top level of My files is at the top level. The web ui sent the top level as
  `root`, which the server wrote into the folder's metadata as its parent, a folder that does not exist: the web ui
  then listed it in the trash, where emptying the trash removed it, and the reMarkable saw it as an orphan. The
  server now writes no parent. A folder that already has `root` is at the top level for the web ui, for **Empty
  trash**, which leaves it and what is in it alone, and for Obsidian; moving or renaming it writes no parent.
- **Import:** an `.rmdoc` added at the top level, or restored from the archive, goes into the folder its metadata
  names only when that folder is in the library, else to the top level. Before, a folder of the tablet or account it
  came from made it an orphan, listed in the trash and removed with it.
- **Obsidian:** the fold leaves a drawing in the vault that a note shows as a Markdown link or by a part of its
  path, or that a canvas has a card for. Before, only a wiki link with the whole path or the name alone counted.
- **Obsidian:** the fold shows both of two ink notes of one note that have the same name in the section (two
  without a date). Before, the second one's drawing replaced the first one's.
- **Obsidian:** an embed you put inside a note's **Handwriting** section stays in the note. A document with text
  highlights from an older firmware counts as written on.
- **Obsidian:** an answer of the vault's database that cannot be read ends the pass with what was wrong. Before,
  it was read as an empty list or as "no changes seen yet": files were taken for gone, or the whole database was
  read again. A file whose document cannot be read (another passphrase) is named in the status and stops the
  pass, and a piece of a file the database refuses stops that file from being written.
- **Obsidian:** nothing written on a note's document is deleted when the note's PDF is drawn again. The PDF it was
  on stays with the note as an earlier version, and a page file the server cannot read goes onto the new PDF with
  the rest. Before, the kept PDF was deleted once its handwriting was on the new one, and a page holding only typed
  text was deleted with it.
- **Obsidian:** a note keeps what is kept and shown for it through **Edit as notebook** on a state brought over
  from before the note records. Before, the note's record got a new key, and the PDF kept under the old one went
  to Archive instead of coming back.
- **Obsidian:** only a Handwriting section as the server wrote it is replaced. Before, deleting or retyping its
  last line, or a line of your own that started as its first line does, made the server replace everything from
  there to the end of the note.
- **Obsidian:** the server writes and deletes a vault file only when it is still the one it read. Before, an edit
  that reached the vault a moment earlier (a phone coming online) was written over.
- **Obsidian:** what a note's section showed of earlier documents stays in the vault when the note is deleted,
  renamed or no longer sent. Before, it was deleted.
- **Obsidian:** folding a vault leaves an ink note whose pages it cannot read, takes an ink note for a drawing of
  the document on the reMarkable only when the earlier version recorded that, leaves a drawing another note still
  shows, and is finished at the next pass when it is cut short.
- **Obsidian:** a document is deleted or replaced only when it is known to hold nothing written. Before, a
  document whose files could not be read was taken for one with nothing on it.
- **Trash:** emptying the trash in the web ui removes a folder with everything in it, at any depth, in one change.
  Before, it removed each item on its own and a folder's documents stayed behind, pointing at a folder that was
  gone; the reMarkable showed them in its trash and could not delete them. Such entries, whose folder no longer
  exists, now show in the web ui's trash, and **Empty trash** removes them. Deleting a folder forever removes what
  is in it too. The log names every entry removed.
- **Obsidian:** a page the server writes names its author in the byte order the reMarkable stores (the order
  `.content` writes), so typing on a new note page finds its author instead of adding it a second time. rmapi is
  pinned at `bdac351`, whose ink writer stores authors that way.
- **Paprika:** an answer from Paprika that cannot be read (an error page, a list that is not a list) no longer
  shows that list as empty on the reMarkable: the list kept is shown, and the settings page names the error until
  the next good answer. `state.json` is written only when it changed, no longer on every check, and while it is
  written the app's other requests are answered.
- **Sync:** a blob the reMarkable uploads is on disk before it gets its name, as the server's own blobs already
  were, so a power cut cannot leave a root that names a short blob. A blob the server would write again is left as
  it is when its kept crc32c shows it already holds those bytes; one of the right size with other bytes is written
  again.
- **Obsidian:** a state or records file that is there and cannot be read no longer counts as empty. The vault's
  sync stops with the file's name and the reason, and the file is left as it is; before, everything was brought
  in and sent again and the file was written over.
- One document whose files cannot be read (a missing blob, an unreadable `.metadata`) no longer blocks every web
  ui, Obsidian and Paprika change of its user: it is kept as it is, and the log names it with the reason.
- **Obsidian:** the plugin's **Edit as notebook** on a note that has not reached the reMarkable yet (one written a
  moment ago) is carried out as soon as the note is sent, as the plugin says. It was refused before, and the note
  arrived as a PDF.
- **Obsidian:** **Back to PDF** or **Edit as notebook** on a document written on, asked for before the server has
  brought that handwriting into the vault, finishes the switch. It stopped halfway before (the note had just moved
  into a folder of its own), so a second tap replaced the PDF that showed the handwriting with a plain one and left
  the notebook in the archive with nothing to bring it back.
- **Accounts:** a reMarkable paired with an account name as typed ("Admin Example") keeps syncing when the account
  is saved under its kept characters (`AdminExample`): its token opens that account instead of being refused, which
  signed the reMarkable out.

- **Sign-in:** an account name typed with characters the server leaves out, such as a space, signs in to the account
  saved without them ("Admin Test" to AdminTest), and **Create your account** shows the name as it is saved.
- **Sync:** a document's size in a root the server writes (web ui edits, Obsidian, Archive) is again the sum of its
  files, as the reMarkable counts it, so the reMarkable no longer finds "mismatched size" and uploads its whole
  library after each of them.

- **Sync:** the reMarkable's check for files before an upload is answered with the files the server lacks and with
  the checksum it verifies, so it no longer logs "Checkmissing checksum failed" and re-uploads what is missing.

- **Sync:** the replies of `/sync/v3/root` carry the checksum the reMarkable verifies, as `/sync/v4/root` did.

- **Obsidian:** a switch that cannot finish no longer stops a note from syncing. The PDF or notebook is drawn before
  the copy it replaces leaves the reMarkable, and when the new one still cannot be put there the note is sent again
  at the next sync; before, the note was taken for deleted on the reMarkable and listed under **No longer synced**.
- **Obsidian:** nothing is switched while **Pause everything** is on; a notebook made then was not kept in step with
  its note.
- **Obsidian:** **Get rmobsidian-3.29.qmd** on the Switching page opens rMObsidian's releases; the link to the
  latest release led nowhere while rMObsidian had release candidates only.
- **Obsidian:** after a request from the reMarkable's menu the settings show the new state at once, and a switch
  that did not go through is in **Recent activity** with its reason.

- **Obsidian:** a switch asked for twice happens once. **Edit as notebook** and **Back to PDF** name what the
  document becomes, so a second tap, one made while the first is carried out, or one on the document the reMarkable
  still shows before it synced, changes nothing; five quick taps made five new documents before. rMObsidian's menu
  entry sends the name from its next version on, and the entry installed now is answered as before.

- **Obsidian:** handwriting stays visible across a switch. **Back to PDF** on a notebook written on gives a PDF of
  the notebook as it looks, with its handwriting, and **Edit as notebook** again brings the same notebook back while
  the note is unchanged. A copy written on is no longer left beside the new one on the reMarkable: it goes to
  **Archive**, and its handwriting into the vault under a dated name.

- **Obsidian:** switching a note to a notebook a second time no longer deletes the ink note of the notebook archived
  before it, and the note is no longer archived from the reMarkable as gone. An archived notebook's handwriting is
  kept under a dated name, a document's ink note is taken away only by that document, and a folder the server made
  for a note stays the note's own.

- **Obsidian:** a folder of your own holding one note of its name is a folder to choose, not part of the top level;
  only a folder that holds the note's handwriting counts as the note itself.
- **Obsidian:** a note or notebook archived on the server and restored from Archive syncs again, and switches as before,
  also one archived while it was a notebook, or one restored from the reMarkable's trash.
- **Obsidian:** an empty note, or one ending in empty lines, can be edited as a notebook.
- **Typed text:** a paragraph that wraps has its lines as close as on the reMarkable (45.5 apart, not 69.5), so text
  below a wrapped line no longer drifts away from its highlights and handwriting, in PDFs from the web app and in the
  page images and ink notes in the vault.
- **Obsidian:** the ink note of a notebook shows its pages as images the width of the note, with the PDF a link away.
- **Obsidian:** handwriting on a note edited as a notebook comes back to the vault as `<note> (ink notebook)`, and
  **Back to PDF** puts that notebook in **Archive** instead of keeping a copy beside the PDF.
- **Obsidian:** the Switching page hands over the icons of the two archive entries with `config.qml`.
- **Obsidian:** the Switching page's commands no longer make a second copy of each icon without `.svg`: the menu
  entry reads `archive-cloud.svg` and `archive-server.svg`. Copies made before can be deleted from
  `/home/root/.config/rmobsidian/`.
- **Obsidian:** a chosen folder that is gone (all its notes deleted in the vault, or the folder deleted on the
  reMarkable) is no longer chosen.
- **Obsidian:** Back to PDF finds a note by its document, also when the reMarkable holds two documents of its name.
- **Obsidian:** the settings page keeps its settings on screen while a sync runs; **Recent activity** has **Copy all**.
- **Obsidian:** nested numbered lists in sent notes are numbered 1., a., i., as the reMarkable numbers them.
- **Obsidian:** notes are sent to the reMarkable when the data folder is on another disk than the container's
  temporary folder (a Docker volume); a file is copied where it can not be moved there (os error 18).
- Search reads each page on its own thread within a size and time limit, and a page that cannot be read is not
  read again at every start. Deleted text on a page is laid out within a fixed budget.
- An imported `.rmdoc` is checked before anything is stored: one document with a plain id, its files only, and
  limits on its entries and unpacked size; its files are unpacked to the store one at a time.
- The fields of signed blob URLs are delimited, and ids are checked.
- Integrations with an address (WebDAV, FTP, a NAS, a webhook, a calendar) reach this server's own network only for
  an administrator's account or a host `RM_OUTBOUND_ALLOW` names; each redirect is checked and a request has a total
  time limit.
- **Share a copy** is for administrators, and for every account when `RM_SHARING` is `all`; the list of accounts to
  share with is shown only to those who may share.
- **Test connection** for a NAS uses the saved password only with the address, share and user it was saved for.
- A page the tablet shares to a messaging integration is decoded within size and memory limits.
- Removing a device drops the tablet link's Home cloud token only for a device of the account, and a pairing that
  names another account's device leaves that device's tablet link as it is.
- A root must be a stored root index. A missing root comes back from its history instead of an empty one, and a
  device's root that takes away every document outside the trash, or nearly all, waits for the owner, who takes it
  or keeps the library (`/ui/api/root/held`, or the `root` commands, which also list the roots and bring one back).
- `quick-xml` 0.42 and `suppaftp` 13; a path, name or login sent to an FTP server may not hold a control character.
- An uploaded blob must hold what its name says, and a stored blob that does is kept.

## 1.1.0 (2026-12-12)

### Highlights

Notebooks look the way they do on the reMarkable: its own page templates, typed text placed line for line, and ink in
its widths and colours. Search finds the words in notebooks, typed and handwritten, in the web app and, with MyScript
keys, in the reMarkable's own search. Dropbox, Google Drive, OneDrive and Slack join the integrations, and a file or
folder in the web app moves with press and hold.

### New

- **Press and hold to move:** hold a file or folder in My files (with a finger, a pen or the mouse) and it lifts;
  drop it on a folder or a breadcrumb. Holding it over a folder opens that folder, the page scrolls at the edges, and
  Escape or letting go elsewhere puts it back. With a mouse, pressing and moving starts at once.
- **Page templates:** notebook pages are drawn over the reMarkable's own templates (planners, music paper and every
  other one), once they are copied from it and added under **Users and server**, **Page templates**. Hexagon
  templates are drawn without them.
- **Dropbox, Google Drive and OneDrive:** each person connects their own account from the web app; the reMarkable
  browses it, opens its PDF and EPUB files (Google documents as PDF) and saves to it. The administrator registers an
  app with each provider once.
- **Setting up a provider:** for Dropbox, Google Drive or OneDrive not set up yet, the Add integration dialog shows an
  administrator the steps, the redirect address to copy and the `.env` lines to paste; others see who to ask.
- **The logo** stands next to the name at the top left and on the sign-in page.
- **Slack:** pages the reMarkable shares are posted to a channel by a Slack app of your own.
- **Templates by the folder:** drag the folder of templates copied from the reMarkable onto **Page templates**.
- **Copy all** in the server log puts every line shown on the clipboard.
- **Handwriting search on the reMarkable:** with MyScript keys set, the reMarkable's own search (its Handwriting
  filter) finds handwritten words and typed text inside notebooks and opens the page, as with reMarkable's Connect. A
  reMarkable signed in before the keys were set is asked to sign in again by itself.
- **Search in the text:** search in My files finds notebooks by their typed text, and by their handwriting when
  the server has MyScript keys (at most 1,000 pages a month, so the free allowance is not used up), and opens them
  at the page.

### Improved

- **Typed text** is laid out like the reMarkable lays it out (measured on a Paper Pro Move's screen: lines 69.5 apart,
  the first baseline 32.5 below the top of the text, an empty title 31 higher than a line of text), with open fonts of
  nearly the same widths as its own, so lines break where they break on the reMarkable: titles in a serif, the
  reMarkable's sizes and line distances, filled check boxes with the ticked text struck through, and letters of every
  language these fonts cover (no more `?`). The text stays searchable in the PDF.

### Fixed

- **Ink** looks as it does on the reMarkable: the calligraphy pen and the marker are as wide as on its screen (they
  were drawn too thick), colours are the reMarkable's own (a pure red, yellow, blue), and a coloured shader is as
  see-through as the reMarkable stores it.
- **Ink on typed text** sits where it sits on the reMarkable: ink written next to a line of text is drawn on that
  line's baseline, and ink written on an empty line stays on that line.
- **Sharing by email without email set up** no longer leaves the reMarkable at "Sending" for ever: it is told that
  email is not set up, and the attempt is listed under **Sent emails**.
- **Helm chart:** `rm_https_cookie` reached the server under a misspelt name; turning persistence off left the pod
  waiting for a volume; the default storage class is the cluster's own instead of Longhorn; the health checks ask
  `/health`.
- **FTP over TLS** honours **Accept an invalid TLS certificate**, for servers with a self-signed certificate.
- **Messages shown while a page loads**, such as the result of connecting an account, were lost.
- **FTP** works with servers that do not lock a user into their folder (vsftpd's default): paths are given
  relative to the login folder. A server that stops answering is given up on after a minute.

### Known issues

- **Dropbox, Google Drive, OneDrive and Slack** are not yet confirmed with a real account. They should work once set
  up; if one does not, please open an issue with the server log around it.

## 1.0.0 (2026-12-12)

### Highlights

The first release of this fork: the server rewritten in Rust, a new web ui, notebooks rendered in the browser, and a
ready-made image for amd64 and arm64 at `ghcr.io/maymipr/rmfakecloud-rs`. Data folders and paired reMarkables of the
original Go server keep working. The repository is `MaymiPR/rmfakecloud-rs` and the image
`ghcr.io/maymipr/rmfakecloud-rs`; the program in it is `/rmfakecloud-rs`, where the original image has
`/rmfakecloud-docker`.

### New

- **Notebooks in the browser:** pages of current reMarkables (`.rm` 6) are drawn with their layers, pens, typed text,
  lists, highlights and page template, on a sheet the size of the reMarkable they were written on.
- **Web ui:** a new interface, light and dark, that works on a phone: My files with folders, search, sorting and drag
  and drop, a reader, Trash, Archive, Activity, Devices, Integrations and Users and server.
- **Files:** rename, move (also by dragging onto a folder), upload into any folder, download as PDF or `.rmdoc`,
  several at once.
- **Trash:** deleting moves a document to the trash, as on the reMarkable; put it back or empty the trash.
- **Archive:** takes a document off the reMarkables and keeps it on the server; restore puts it back in its folder.
- **Sharing:** gives another account its own copy of a document, which reaches their reMarkable at once.
- **Live updates:** the web ui follows syncs and changes from other tabs, with a short note for what matters.
- **Activity:** the history of an account, its sent emails and its shares.
- **Devices:** the pairing code with its steps, paired devices with a name of your choice, unpairing from the web.
- **Accounts:** add, edit and delete accounts, make or remove administrators, rename accounts (your own too);
  reMarkables stay paired through a rename.
- **Server log** for administrators in the web ui.
- **Image:** `ghcr.io/maymipr/rmfakecloud-rs`, built for amd64 and arm64 after every test passed.
- **Optional:** events to NATS for other programs, and a live backup to S3-compatible storage.

### Improved

- **PDF export** keeps every page of a PDF, puts ink on the page it belongs to, turns ink on landscape pages, and
  skips a page it cannot draw instead of failing.
- **The reMarkables are told to sync** after a rename, move, delete or new folder in the web ui.
- **Security:** no password hash in any answer, accounts cannot be overwritten, local folder integrations stay in
  their folder, unpairing revokes the device's token, request sizes are limited.

### Fixed

- **The reader** reads PDFs in a background worker again; its address was not resolved when the web ui was
  built, so large documents were read on the page itself.
- **Upstream fixes ported:** fractional `textScale` (#499), an empty root for new accounts (#512), half a TLS
  setting (#511), WebDAV listing and uploads (#496, #461), document sizes of 0 (#349).

### Known issues

- **Templates other than lines, margin, checklist, grid and dots** are drawn blank.
- **Typed text** is set in Helvetica, so a long paragraph can break at another word than on the reMarkable.
- **Not yet run against the real services:** WebDAV, FTP, SMTP with TLS, NATS and S3 storage; the helm chart.
