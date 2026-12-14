# Paprika

The server puts the pantry and the grocery lists of a [Paprika](https://www.paprikaapp.com) account on the reMarkable,
the way the [rMPaprika](https://github.com/MaymiPR/rMPaprika) Server does, without a server of its own:

- **The lists on the reMarkable.** The rMPaprika app (an [AppLoad](https://github.com/asivery/rm-appload) app) shows
  the pantry and one tab per grocery list, grouped by Paprika's aisles.
- **Ticks both ways.** A tick on the reMarkable is a tick in Paprika on your phone a moment later; a change on a
  phone shows on the reMarkable by itself.
- **Moving and removing.** Out-of-stock pantry items go onto the default grocery list, purchased items go into the
  pantry, and ticked items can be deleted.
- **New items.** An item typed or written with the pen is filed under its aisle: as Paprika's own ingredient list
  files it, then as you filed the same thing before, then by a built-in list of common groceries.

The app holds no data and no rules: it draws what the server sends and sends every tap back. Paprika stays the master
list.

## Connect

1. In a Paprika app, open **Settings**, **Cloud Sync**, and note the account it syncs with.
2. In the web app, **Integrations**, **Add integration**, kind **Paprika (pantry and groceries)**. Enter that
   account's e-mail address and password, then **Connect Paprika**.

The server signs in at Paprika before it keeps anything, and says so when Paprika refuses the login. The login is kept
on the server for your account only, in `users/<name>/paprika/config.json` (readable by the server alone); the
password is never shown again and never written to the log. The Paprika page opens; later, the **Paprika** row in
**Integrations** opens it again. Each account of the server connects its own Paprika account.

## The app on the reMarkable

The app needs a reMarkable in developer mode with [xovi](https://github.com/asivery/xovi) and AppLoad. Its folder
`rmpaprika` comes from rMPaprika's [latest release](https://github.com/MaymiPR/rMPaprika/releases/latest) and goes
into `/home/root/xovi/exthome/appload/` on the reMarkable.

The app reads this server's address and a token from its settings file:

1. On the Paprika page, **Download config.qml**. It holds this server's address followed by `/paprika`, and a token
   made for the app. The token is shown once; the server keeps a fingerprint of it, not the token.
2. Give the reMarkable's address (`10.11.99.1` over the USB cable), and copy the commands shown. They run on the
   computer with the file, with [ssh](https://man.openbsd.org/ssh) and [scp](https://man.openbsd.org/scp), and ask
   for the reMarkable's SSH password (under **Settings**, **Help**, **About**, **Copyrights and licenses**):

   ```sh
   cd ~/Downloads
   ssh root@10.11.99.1 "mkdir -p /home/root/.config/rmpaprika"
   scp config.qml root@10.11.99.1:/home/root/.config/rmpaprika/config.qml
   ssh root@10.11.99.1 "chmod 600 /home/root/.config/rmpaprika/config.qml"
   ```

3. Close the app on the reMarkable and open it again.

**Make a new token** replaces the token: the app then needs the new `config.qml`. The file's `tickedLast` and
`scrolling` are the starting values of the two choices on the app's own settings screen (ticked items go to the
bottom; long lists scroll instead of pages); a choice made in the app wins.

The app talks to the server at `/paprika/api/`, on the server's own address; it needs no other port.

## The Paprika page

| Part | What it does |
|---|---|
| Status | Running, the last check failed and why, or Paprika asked for a pause and until when; when Paprika was last asked; whether the app is open; how many items the pantry and each list hold; changes on their way to Paprika; handwritten lines waiting in the app. **Check now** asks Paprika at once |
| The app on the reMarkable | `config.qml` with a token, and the commands that put it on the reMarkable |
| Account | The Paprika login. **Change the login** signs in again; another account replaces the lists of this one |
| While the app is open | How often Paprika is asked whether something changed: every minute unless set otherwise, or only when the app's refresh button is tapped |
| While the app is closed | The same while nobody looks: every 15 minutes unless set otherwise, or never. The app asks Paprika when it opens |
| Items written with the pen | Whether the server has MyScript keys ([CONFIGURATION.md](../CONFIGURATION.md)). They are the keys of the reMarkable's own handwriting conversion; without them items are typed |
| A page in the library | Keeps the lists as a document as well, and in which folder: see below |
| The connection | An address called after every good check, at most once a minute (an [Uptime Kuma](https://github.com/louislam/uptime-kuma) push monitor, for example); **Disconnect** |

## How it treats Paprika

Paprika's cloud sync has no published API, and its servers refuse a client that asks too often. The server therefore
asks as little as it can:

- One small request says which lists changed; only those are downloaded.
- Taps made within two seconds go to Paprika as one upload, and Paprika's apps are told to fetch it.
- When Paprika answers "too many requests", the server leaves it alone for five minutes and then asks 15 seconds less
  often, up to every two minutes. Every half hour without a complaint takes 15 seconds off again. The app says until
  when the pause lasts; taps made meanwhile are kept and sent afterwards.
- A login Paprika refuses is not tried again until it is entered again or **Check now** is chosen.

A change made on the reMarkable shows there at once and is kept on the server until Paprika has taken it, also
through a restart of the server.

## Handwritten items

In the app, **+ Add item**, then **Pen**: one item written on the line is read by
[MyScript](https://developer.myscript.com/) and added. A line that cannot be read with confidence (fewer than two
letters, or signs that are not part of a name) waits on the list under **Check these**, where **Add** takes it as
read and **Drop** forgets it.

## A page in the library

**Keep the lists as a document** puts the PDF document `Pantry and groceries` into the library folder named on the
Paprika page (`Kitchen` unless set otherwise; the folder is made when it is missing). It is for the pen, on a
reMarkable without the app or beside it: the pantry first, then every grocery list, each row with a box to tick. The
page is the size of the Paper Pro Move's screen.

| With the pen | What happens |
|---|---|
| A tick in a row's box | The same as a tap in the app: a grocery item is bought, a pantry item is out of stock; a tick on a ticked row undoes it. A tick on a **Move** row under the title moves those items |
| A line through an item | The same as a tick in its box |
| A line of writing under **Write new items here** | Read by MyScript and added to that grocery list; a line that cannot be read with confidence waits under **Check these**, where a tick adds it and a line through it drops it |

The server reads the marks once the reMarkable has synced and the document has stayed the same for a few seconds,
applies them, and draws the page again without them, in place. It also draws the page again when the lists change in
Paprika or in the app. The document can be moved or renamed on the reMarkable and is still kept up to date; when it
is deleted there, a new one is made in the folder. Turning the setting off leaves the document where it is.

## Moving from the rMPaprika Server

The rMPaprika Server and this integration can run side by side: each is a client of Paprika of its own. Running both
doubles the requests to Paprika, so stop the old one once the app uses this server.

1. Connect Paprika here and put the new `config.qml` on the reMarkable, as above. The app's `url` changes from the
   rMPaprika Server's address to this server's address followed by `/paprika`, and its token to the one made here.
2. Open the app and tick an item; it is ticked in Paprika on your phone a moment later.
3. Stop the rMPaprika Server, in its folder on the machine that runs it, with
   [`docker compose down`](https://docs.docker.com/reference/cli/docker/compose/down/):

   ```sh
   docker compose down
   ```

Handwritten lines still waiting under **Check these** on the rMPaprika Server are not brought over: add or drop them
in the app before the move.
