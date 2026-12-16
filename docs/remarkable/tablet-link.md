# The tablet link

The tablet link lets this server run fixed actions on a reMarkable from the web ui, so a step that needs the tablet
does not need a terminal. It is opt-in, for admins, one tablet at a time, and Unlink takes it away again.

The server makes an SSH key of its own for the tablet and puts it in the tablet's `authorized_keys`, limited to one
program, the link's dispatcher ([`tablet/link.sh`](../../tablet/link.sh)). With that key the tablet runs nothing but
the dispatcher's named actions, whatever the server sends. The link needs the tablet's own SSH server (Dropbear), so
SSH must be on: over USB, or on Wi-Fi with developer mode on the Paper Pro family. The tablet says whether it is
locked before its SSH greeting; a locked tablet that refuses SSH is asked to be unlocked first.

## Link a tablet

1. In the web ui, open **Devices**, choose the tablet, then **Link**.
2. Type the tablet's address: `10.11.99.1` over USB, or its address on home Wi-Fi, and choose **Connect**. The server
   keeps the tablet's host key.
3. Type the tablet's root password (under **Settings**, **Help**, **About**, **Copyrights and licenses**) and choose
   **Link**. The server uses it once to write the dispatcher and its key, then checks the link with the key alone.

**Check:** the tablet's page says **Linked** with its software version, and **Check link** says the link works.

Without the password, **Use a command instead** shows one command: run it in an SSH session on the tablet, which
writes what linking writes, then choose **Check link**. The command also shows when the tablet refuses the password.

## Actions

A linked tablet's page in **Devices** has its actions. Each one first says what it reads and writes, and runs only
once that is confirmed; each checks the tablet's software version and that the link on the tablet is this server's.

| Action | What it does |
|---|---|
| **Fetch templates** | Reads the tablet's page templates (`/usr/share/remarkable/templates/*.template`) and keeps each valid one in this server's templates folder, as **Users and server**, **Page templates** does. Nothing on the tablet changes |
| **Check link** | Asks the dispatcher whether the link works, and the tablet's software version |
| **Unlink** | Takes the key off the tablet (see below) |

A link made by an older version of this server says so: link the tablet again to update its dispatcher.

## What is kept, and where

| On the tablet | What it is |
|---|---|
| `/home/root/.homecloud/link.sh` | The dispatcher |
| `/home/root/.ssh/authorized_keys` | One line: this server's key with `command="/home/root/.homecloud/link.sh rmfakecloud-link-<device>"` and no forwarding or terminal |

| On the server, in the data folder | What it is |
|---|---|
| `tablets/<device>/id_ed25519` | The server's private key for this tablet, readable by the server alone (0600, in a 0700 folder) |
| `tablets/<device>/id_ed25519.pub` | Its public half |
| `tablets/<device>/link.json` | The address, the pinned host key, when it was linked and the tablet's software version |

The password is never written or logged. The log has one audit line for each action: who, which device, which action
and how it ended, without addresses, keys or passwords.

## Limits

- **Home Wi-Fi or USB only:** the tablet's address must be on a private network and not a Tailscale address
  (100.64.0.0/10). There Tailscale SSH answers instead of Dropbear and does not read `authorized_keys`, so the link's
  limits would not hold. Away from home, use the commands under **Add a tablet from a computer**. The web ui itself
  may be opened over Tailscale to link a tablet that is at home.
- **Host key:** the key seen at first contact is pinned. A tablet that answers with another key is refused: unlink
  and link again, after making sure it is the same tablet.
- **Writes:** an action writes only under `/home/root/`, and never under the paths of the bootloader, the partitions,
  the A/B slots, the update mechanism or the firmware; a plan with any other write fails before it starts.
- **Software:** the link checks the tablet's version and refuses one it was not checked on (today 3.29).
- **Unlink** removes the key from the tablet, and the dispatcher when no other server's key uses it, then forgets the
  link. When the tablet is not reachable the link is forgotten here and the key stays on the tablet until it is
  linked again.
