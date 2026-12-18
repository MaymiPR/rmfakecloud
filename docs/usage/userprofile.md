# Accounts and their files

Each account is a folder in the data folder, `users/<name>/`, named after the user name typed at sign-in.

## The profile

The account itself is `users/<name>/.userprofile`, a YAML file:

| Entry | What it holds |
|---|---|
| `password` | The password, as an Argon2 hash |
| `email` | The address emails from the reMarkable are sent from (or `Reply-To`, with `RM_SMTP_FROM`) |
| `name` | The name shown in the web ui |
| `isadmin` | Whether the account administers the server: accounts, roles, the server log |
| `sync15` | Whether the account uses sync 1.5 ([diff-sync.md](diff-sync.md)); new accounts do |
| `integrations` | The account's integrations ([integrations.md](integrations.md)) |
| `revokeddevices` | The account's own devices that were unpaired, each with its latest unpair time: their older device and user tokens are refused. An entry stays for good, since a device token never expires |

Everything in it is also changed from the web ui (**Users and server**, **Account**, **Integrations**) or from the
command line ([CONFIGURATION.md](../CONFIGURATION.md#accounts-from-the-command-line)). Edit the file by hand only
while the server is stopped.

## The documents

| Path in `users/<name>/` | Holds |
|---|---|
| `sync/` | Sync 1.5: every file of every document by its hash, the current root in `root`, and every earlier root in `.root.history` |
| `<id>.metadata`, `<id>.zip` | Sync 1.0: a document's settings and its files |
| `trash/` | Sync 1.0: documents in the reMarkable's trash |
| `archive/` | Documents archived from the web ui, one `.rmdoc` each |

> **Warning:** the reMarkable takes what is in these folders as the truth. A file deleted here by hand is deleted on
> the reMarkable at its next sync.
