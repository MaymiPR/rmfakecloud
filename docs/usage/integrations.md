# Integrations

Integrations are other storage the reMarkable can browse, open files from and save to (reMarkable software 2.10 and
later), and, from software 3.17, messaging services that receive a page. Add, edit and remove them in the web ui
under **Integrations**; they appear on every reMarkable of the account.

| Kind | What it connects to |
|---|---|
| WebDAV | Any WebDAV server, for example Nextcloud or ownCloud: `https://cloud.example.com/remote.php/dav/files/<user>/` |
| FTP | An FTP server: `ftp.example.com:21`, `ftpes://ftp.example.com` for TLS on the same port, `ftps://ftp.example.com` for TLS on port 990. Active transfers if the server needs them |
| Folder on the server | A folder on the server's machine (see below) |
| Messaging webhook | Sends a page to an address of yours (see below) |
| Calendar (ICS) | Shows the events of a calendar feed on the reMarkable |
| Dropbox | Listed, but does nothing yet |

WebDAV is tested against Nextcloud, FTP against vsftpd with and without TLS, on every change. For a server with a
self-signed certificate (a NAS, often), tick **Accept an invalid TLS certificate**.

## Folder on the server

For safety, a folder on the server's machine cannot be added or changed from the web ui: a person with access to the
web ui could otherwise read any folder the server can. Add it to the account's `.userprofile`
([userprofile.md](userprofile.md)) while the server is stopped:

```yaml
integrations:
  - provider: localfs
    id: CHANGE_ME_UNIQUE_ID
    name: Books
    path: /data/library
```

`id` is any text that no other integration of the account uses; `path` is the folder as the server sees it (inside
the container, so mount it into the container first). The integration cannot reach outside that folder.

## Messaging webhook

reMarkable built messaging for Slack: a page is sent, its handwriting transcribed, and both posted. A webhook
integration sends the page to an address of yours instead: an automation platform such as [n8n](https://n8n.io/) or
[Make](https://www.make.com/), or a service of your own, which then decides what happens to it.
