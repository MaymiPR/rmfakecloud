# The Read on reMarkable browser extension

reMarkable's [Read on reMarkable](https://chromewebstore.google.com/detail/read-on-remarkable/bfhkfdnddlhfippjbflipboognpdpoeh)
extension for Chrome sends web pages to the reMarkable through the cloud. A copy of it with your server's address in
place of reMarkable's works with rmfakecloud.

> The server answers the extension's requests, including the preflight requests browsers send first, but this
> version has not been tried with the extension itself. Reports are welcome.

## With the script

On a Linux or macOS `[computer]` with `wget` and `unzip`:

```sh
scripts/generate_remarkable_chrome_extension.sh rmfakecloud.example.com
```

The script downloads the extension from the Chrome Web Store, replaces reMarkable's addresses
(`internal.cloud.remarkable.com` and `webapp-production-dot-remarkable-production.appspot.com`) with yours, and leaves
the result in `artefacts/bfhkfdnddlhfippjbflipboognpdpoeh`. Give the host name only, without `https://` or a
trailing slash.

## By hand

1. Install the extension from the Chrome Web Store.
2. Find its folder: `chrome://version` shows the **Profile Path**; the extension is in
   `<Profile Path>/Extensions/bfhkfdnddlhfippjbflipboognpdpoeh/<version>`.
3. In `manifest.json` and every `.js` file there, replace `https://internal.cloud.remarkable.com` and
   `https://webapp-production-dot-remarkable-production.appspot.com` with your server's address (the same as
   `STORAGE_URL`).

## Load it

1. Open `chrome://extensions` and turn on **Developer mode**.
2. Choose **Load unpacked** and pick the changed folder.

**Check:** **Send to reMarkable** on a web page puts the page on the reMarkable at its next sync.

The feature was first discussed in the original project's [issue #67](https://github.com/ddvk/rmfakecloud/issues/67).
