# Connections: the cloud sign-ins, the NAS, Obsidian, Paprika and the mods.
# Run by ui.py in one namespace with the other areas, in its order: what an area before this one set up is here.

page.goto(base + "/integrations?oauth_error=the%20provider%20says%3A%20no")
page.wait_for_selector("text=Could not connect: the provider says: no", timeout=15000)
check(page.url.endswith("/connections"), "coming back from a refused sign-in, at the old address, shows why and tidies the address")


def conn(name):
    # a connection's row in the list: a link to its own page
    return page.locator(".cn-list .k-row", has_text=name).first


def add(name):
    # Add a connection is a page of kinds; each kind opens its own setup page
    page.goto(base + "/connections/add")
    page.locator(".cn-kind", has_text=name).first.click()
    page.wait_for_url("**/connections/add/*", timeout=15000)
    page.wait_for_selector(".k-pagehead h1", timeout=15000)
    # what the page reads first (whether the server has an app for a cloud kind) is in
    page.wait_for_function("() => !document.querySelector('.k-group[role=status]')", timeout=15000)


page.get_by_role("link", name="Add a connection").first.click()
page.wait_for_url("**/connections/add", timeout=15000)
kinds = page.locator(".cn-kind b").all_inner_texts()
check(len(kinds) >= 12 and "Mods" in kinds and "Obsidian" in kinds and "Paprika" in kinds, "Add a connection shows every kind as a tile, Mods too for an admin: %s" % kinds)
check(not [k for k in kinds if "inbox" in k or "files" in k.lower()], "the vault inbox is gone and the vault under Import files is a switch on the Obsidian page, not a kind")
add("A folder on this server")
page.locator("input[name=name]").fill("Shelf")
page.locator("input[name=path]").fill("/tmp")
page.get_by_role("button", name="Save", exact=True).click()
page.wait_for_selector(".k-result.failed", timeout=15000)
check(".userprofile" in page.inner_text(".k-result.failed") and page.get_by_role("button", name="Try again").count() == 1,
      "a refused connection says why where Save was, and offers Try again")
add("FTP")
check(page.locator(".k-result").count() == 0, "another kind starts clean")
check(page.locator("input[type=checkbox][aria-label='Accept an invalid TLS certificate']").count() == 1, "an FTP connection can accept a self-signed certificate")
check(page.locator(".cn-steps > li").count() == 4 and page.locator(".cn-steps > li h3").first.inner_text() == "Where is it?", "a form kind is set up in numbered steps")
add("Dropbox")
check(page.get_by_role("button", name="Connect", exact=True).count() == 1, "Dropbox is connected by signing in when the server has an app")
page.get_by_role("button", name="Connect", exact=True).click()
page.wait_for_selector(".k-result.failed", timeout=15000)
check("name" in page.inner_text(".k-result.failed"), "without a name it says to give one, and goes nowhere")
add("Google Drive")
guide = page.locator(".cn-guide")
check(guide.locator(".cn-steps > li").count() == 3 and guide.locator(".cn-sub li").count() >= 4 and "/ui/api/integrations/oauth/callback" in guide.inner_text(), "without an app the page walks the administrator through the setup")
check(page.get_by_role("button", name="Connect", exact=True).count() == 0 and "once the server has these lines" in page.inner_text(".page"),
      "and it offers no Connect yet, saying when it will")
sent = []
page.on("request", lambda r: sent.append(r.url) if r.method != "GET" else None)
guide.locator("input[name=setup-id]").fill("my-client-id")
lines = guide.locator("pre").inner_text()
check(lines == "RM_GOOGLE_CLIENT_ID=my-client-id\nRM_GOOGLE_CLIENT_SECRET=CHANGE_ME", "the keys typed fill in the .env lines to copy")
check(not sent, "and they are not sent to the server")
shot("integration-setup")
add("Slack")
check(page.locator("input[name=accesstoken]").count() == 1 and page.locator("input[name=channel]").count() == 1, "Slack asks for a bot token and a channel")
page.set_viewport_size({"width": 375, "height": 800})
add("NAS (SMB)")
wide = page.evaluate("() => document.documentElement.scrollWidth")
check(wide <= 375, "a setup page fits a 375 px phone: %d" % wide)
shot("connection-setup-phone")
page.goto(base + "/connections/add")
wide = page.evaluate("() => document.documentElement.scrollWidth")
check(wide <= 375, "Add a connection fits a 375 px phone: %d" % wide)
shot("connection-kinds-phone")
page.set_viewport_size({"width": 1280, "height": 800})
add("Obsidian")
check(page.locator("input[name=name]").count() == 0 and page.locator(".cn-steps > li").count() == 3, "an Obsidian vault is connected with LiveSync's setup link, in three steps")
page.locator("textarea[name=setupuri]").fill("https://example.com/not-a-setup-uri")
page.get_by_role("button", name="Connect", exact=True).click()
try:
    page.wait_for_selector(".k-result.failed:has-text('not a LiveSync setup URI')", timeout=15000)
    check(True, "a wrong setup URI says what is wrong")
except Exception:
    check(False, "a wrong setup URI says what is wrong: " + " | ".join(page.locator(".k-result").all_inner_texts()))
if os.environ.get("E2E_OBSIDIAN_URI"):
    # with a vault to connect to (tests/livesync): the whole page
    page.locator("textarea[name=setupuri]").fill(os.environ["E2E_OBSIDIAN_URI"])
    page.locator("input[name=setuppass]").fill(os.environ.get("E2E_OBSIDIAN_PASS", ""))
    page.get_by_role("button", name="Try again").click()
    page.wait_for_url("**/connections/obsidian", timeout=30000)
    page.wait_for_selector("text=Pause everything", timeout=60000)
    check(page.locator(".places a:has-text('Obsidian')").count() == 0, "a connected vault opens its settings in Connections, with no tab of its own")
    page.wait_for_selector(".ob-status.ok", timeout=60000)
    check(True, "the first sync reports how it went")
    check(page.locator("h1 .ig-dot.on[aria-label='Status: On']").count() == 1 and "Running" not in page.locator(".ob-status").inner_text(), "the page says how it is doing with a dot before its name, not a word")
    shot("obsidian")
    gone = page.evaluate("async () => (await fetch('/ui/api/obsidian/fold')).status")
    check(page.get_by_text("Handwriting is shown inside each note now").count() == 0 and gone == 404, "there is no fold to offer: the one-time move of the old layout is gone (" + str(gone) + ")")
    check(page.get_by_role("switch", name="Show the vault under Import files").is_checked(), "a vault just connected shows under Import files")
    listed = "async () => (await (await fetch('/ui/api/integrations')).json()).filter((i) => i.Provider === 'obsidianfiles').length"
    check(page.evaluate(listed) == 1, "a vault just connected is one storage integration for the reMarkable")
    page.get_by_role("switch", name="Pause everything").check()
    page.wait_for_selector(".ob-status.paused", timeout=60000)
    dot = page.locator("h1 .ig-dot.paused")
    check(dot.get_attribute("aria-label") == "Status: Paused", "pausing shows at once, as a ring")
    dot.hover()
    tip = page.locator("[role=tooltip].tip")
    tip.wait_for(timeout=3000)
    check(tip.inner_text() == "Status: Paused" and dot.get_attribute("title") is None, "a dot's words show in the web ui's own tooltip, not the browser's")
    page.mouse.move(0, 0)
    page.get_by_role("switch", name="Pause everything").uncheck()
    page.get_by_role("button", name="Choose folders").first.click()
    page.wait_for_selector("dialog .ob-tree", timeout=15000)
    check(page.locator("dialog .ob-tree-row").count() >= 1, "the folders to send are chosen in a tree")
    page.locator("dialog").get_by_role("button", name="Cancel").click()
    page.goto(base + "/connections")
    page.wait_for_selector(".cn-list", timeout=15000)
    check(page.locator(".cn-list .k-row").count() == 1, "the vault under Import files has no row of its own in Connections")
    conn("Obsidian").click()
    page.wait_for_url("**/connections/obsidian", timeout=15000)
    check(True, "the Obsidian row in Connections opens its settings")
    # the front page: one Settings box, then folder rows that each open a page
    check(page.locator(".page details, .page summary, .page [aria-expanded]").count() == 0, "nothing on the page folds")
    check(page.locator(".ob-group > h2").first.inner_text().strip() == "Settings", "the everyday settings are one box named Settings")
    check("Nothing syncs until you turn this off" in page.locator(".ob-row small").first.inner_text(), "a setting says itself in one line")
    check(page.get_by_text("Send by email to the vault").count() == 0, "Send to vault needs no setup, so the page shows no email address")
    check([t.strip() for t in page.locator(".ob-nav strong").all_inner_texts()] == ["Notes and notebooks", "Removing", "Switch notes on the reMarkable", "Advanced"], "the rest are folder rows")
    page.get_by_role("switch", name="Show the vault under Import files").click()
    page.wait_for_function("async () => !(await (await fetch('/ui/api/obsidian')).json()).importFiles", timeout=15000)
    check(True, "the vault leaves Import files with its switch")
    page.locator(".ob-nav", has_text="Switch notes on the reMarkable").click()
    page.wait_for_url("**/connections/obsidian/switch", timeout=15000)
    guide = page.locator("section.ig-guide")
    check("Not set up" in guide.locator(".ig-group-state").inner_text(), "the guide says it is not set up")
    check([s.strip() for s in guide.locator(".ig-step > .ig-step-body > strong").all_inner_texts()] == ["Download the files", "Copy them to the reMarkable", "Restart xovi"], "the menu entry is set up in three steps")
    commands = guide.locator("pre[aria-label=Commands]").inner_text()
    check("config.qml" in commands, "the guide gives the commands that put its files on the reMarkable")
    check(not commands.startswith("cd ") and "open a terminal in the folder" in guide.locator(".ig-commands-where").inner_text().lower(), "the commands are only the commands, after one line on where to run them")
    check("archive-server.svg" not in commands and " cp " not in commands, "the commands put config.qml and the menu entry in place, and no icons")
    check("/MaymiPR/rMObsidian/" in guide.get_by_role("link", name="rmobsidian-3.29.qmd").get_attribute("href") and "Send to vault as PNG" in guide.inner_text() and "Back to PDF" not in guide.inner_text(), "the menu entry is offered at the version this server answers, under its own labels")
    with page.expect_download():
        guide.get_by_role("button", name="Download the files").click()
    page.wait_for_selector("button:has-text('Make a new config.qml')", timeout=15000)
    check(guide.locator(".ig-step.is-done").count() == 1, "the step is marked done once a config.qml is made")
    page.reload()
    page.wait_for_selector("section.ig-guide", timeout=30000)
    guide = page.locator("section.ig-guide")
    check("has not asked since this server started" in guide.locator(".ig-group-state").inner_text(), "a config.qml made before is told, and whether the reMarkable used it")
    guide.get_by_role("button", name="Make a new config.qml").click()
    check("stops working" in page.inner_text("dialog"), "making another config.qml warns that the one on the reMarkable stops working")
    page.locator("dialog").get_by_role("button", name="Cancel").click()
    shot("obsidian-guide")
    page.goto(base + "/connections/obsidian/vault")
    page.wait_for_selector("h1:has-text('Advanced')", timeout=30000)
    check(True, "the old address of Advanced opens its page")
    rows = page.locator(".ob-group .ob-row strong").all_inner_texts()
    check(page.locator(".ob-group select").count() == 0 and page.get_by_role("radiogroup", name="When a note changes in both places").get_by_role("radio").count() == 4, "every choice is shown at once, not in a dropdown")
    check(rows[0] == "When a note changes in both places" and not any("rMObsidian" in r for r in rows), "Advanced holds what is rarely changed, and no longer brings over rMObsidian's state")
    page.locator(".ob-group").get_by_role("button", name="Disconnect").click()
    page.locator("dialog").get_by_role("button", name="Disconnect").click()
    page.wait_for_url("**/connections", timeout=15000)
    page.wait_for_timeout(500)
    check(page.locator(".cn-list [data-kind=obsidian]").count() == 0 and page.evaluate(listed) == 0, "the vault is disconnected, and leaves Import files")
add("Messaging webhook")
page.locator("input[name=name]").fill("Shelf")
page.locator("input[name=endpoint]").fill("https://hooks.example.com/abc")
page.get_by_role("button", name="Save", exact=True).click()
page.wait_for_url("**/connections", timeout=15000)
page.wait_for_selector(".cn-list .k-row:has-text('Shelf')", timeout=15000)
check("Messaging webhook" in conn("Shelf").inner_text(), "a connection is added and listed")
shot("integrations")
check(conn("Shelf").get_by_role("button").count() == 0 and "/connections/item/" in conn("Shelf").get_attribute("href"), "a row is a link to its own page, with no buttons of its own")
conn("Shelf").click()
page.wait_for_url("**/connections/item/*", timeout=15000)
page.wait_for_selector("input[name=endpoint]", timeout=15000)
check(page.locator("input[name=endpoint]").input_value() == "https://hooks.example.com/abc", "its page shows its settings as saved")
page.locator("input[name=name]").fill("Shelf two")
page.get_by_role("button", name="Save", exact=True).click()
page.wait_for_selector(".k-result:has-text('Saved')", timeout=15000)
page.wait_for_selector("h1:has-text('Shelf two')", timeout=15000)
check(True, "Save keeps a change and the page shows it")
page.locator("input[name=name]").fill("Shelf")
check(page.get_by_role("button", name="Save", exact=True).count() == 1, "an edit after a save offers Save again")
page.get_by_role("button", name="Save", exact=True).click()
page.wait_for_selector("h1:has-text('Shelf')", timeout=15000)
page.locator(".cn-remove").get_by_role("button", name="Remove").click()
page.get_by_text('Remove "Shelf"?').wait_for(timeout=15000)
check(page.evaluate("() => document.activeElement && document.activeElement.textContent") == "Cancel", "Remove asks first, with Cancel focused")
page.locator("dialog").get_by_role("button", name="Remove").click()
page.wait_for_url("**/connections", timeout=15000)
page.wait_for_selector("text=No connections yet", timeout=15000)
check(True, "a connection is removed")
# a NAS share: Test says plainly why it cannot connect, and the password never comes back
add("NAS (SMB)")
page.locator("input[name=address]").fill("127.0.0.1:1")
page.locator("input[name=share]").fill("books")
page.locator("input[name=username]").fill("reader")
page.locator("input[name=password]").fill("CHANGE_ME")
page.locator("input[name=name]").fill("Books")
page.get_by_role("button", name="Test", exact=True).click()
page.wait_for_selector(".k-result.failed", timeout=30000)
tested = page.inner_text(".k-result.failed")
check("Can not connect" in tested and "refuses the connection" in tested, "Test says that the NAS refuses the connection: " + tested)
page.get_by_role("button", name="Save", exact=True).click()
page.wait_for_url("**/connections", timeout=15000)
page.wait_for_selector(".cn-list .k-row:has-text('Books')", timeout=15000)
nas_listed = page.evaluate("async () => await (await fetch('/ui/api/integrations')).text()")
check("CHANGE_ME" not in nas_listed and '"PasswordSet":true' in nas_listed, "a NAS's password is kept on the server and only said to be set")
# the saved NAS is checked by itself as the list loads: its row says why it cannot connect
page.wait_for_selector(".cn-list .k-row:has-text('Books') .cn-reason", timeout=30000)
check("Can not connect" in conn("Books").inner_text() and "refuses the connection" in conn("Books").inner_text(),
      "the saved NAS is checked as the list loads and its row says why it cannot connect: " + conn("Books").inner_text())
page.reload()
page.wait_for_selector(".cn-list .k-row:has-text('Books') .cn-reason", timeout=30000)
check("Not checked yet" not in conn("Books").inner_text() and "refuses the connection" in conn("Books").inner_text(),
      "the saved NAS is checked again when the page opens, without a press on Test")
conn("Books").click()
page.wait_for_url("**/connections/item/*", timeout=15000)
page.wait_for_selector("input[name=password]", timeout=15000)
check(page.locator("input[name=password]").input_value() == "" and "Saved" in (page.locator("input[name=password]").get_attribute("placeholder") or ""),
      "its page says the password is saved without showing it")
page.wait_for_selector(".k-notice.bad", timeout=30000)
check("refuses the connection" in page.inner_text(".k-notice.bad"), "its page says at the top why it can not connect")
shot("connection-nas")
# saved for another share with the password left empty: refused, so the saved one never goes to another place
import json as _json
books = [i for i in _json.loads(nas_listed) if i.get("Name") == "Books"][0]
moved = {k.lower(): v for k, v in books.items() if isinstance(v, (str, bool))}
moved.update({"share": "elsewhere", "password": ""})
r = page.request.put(base + "/ui/api/integrations/" + books["ID"], data=_json.dumps(moved), headers={"Content-Type": "application/json", "X-RM-Request": "test"})
check(r.status == 400 and "type the password" in r.text(), "a NAS saved for another share with an empty password is refused: %s %s" % (r.status, r.text()[:200]))
page.locator(".cn-remove").get_by_role("button", name="Remove").click()
page.get_by_text('Remove "Books"?').wait_for(timeout=15000)
page.locator("dialog").get_by_role("button", name="Remove").click()
page.wait_for_url("**/connections", timeout=15000)
page.wait_for_selector("text=No connections yet", timeout=15000)

# the Obsidian page with a vault's answer put in its place (no vault is needed)
vault = {"connected": True, "busy": False, "error": None, "heartbeat": "", "importFiles": False,
         "vault": {"database": "notes", "address": "https://couch.example.com", "encrypted": False, "hiddenPaths": False},
         "settings": {"paused": False, "conflicts": {"mode": "ask"}, "pdf": {"textSize": "medium"}, "ink": {"bringBack": True},
                      "notebooks": {"writeBack": True, "pageImages": True}, "display": {"remarkableNumbers": False},
                      "deletions": {"removal": "trash", "agreed": False, "copyDeleted": "keep"}},
         "folders": {"send": [], "import": []},
         "status": {"version": 1, "ok": True, "paused": False, "time": "2026-01-01T09:00:00", "counts": {}, "trashDays": 30,
                    "trash": [], "notSynced": [], "conflicts": [], "log": []}}
actions = []
page.route("**/ui/api/obsidian", lambda route: route.fulfill(status=200, content_type="application/json", body=json.dumps(vault)))
page.route("**/ui/api/obsidian/action", lambda route: (actions.append(route.request.post_data_json), route.fulfill(status=200, content_type="application/json", body='{"message": "Done"}')))
page.route("**/ui/api/obsidian/import-files", lambda route: (actions.append(route.request.post_data_json), route.fulfill(status=200, content_type="application/json", body='{"ok": true}')))
# what used to unfold on the front page opens in a dialog: the recent activity, what removals wait for
vault["status"]["log"] = ["09:00:01 Sent: Garden plan.md", "09:00:02 Brought in: Meeting, 1 page"]
vault["status"]["waiting"] = {"id": "w1", "count": 12, "items": ["Notes/Note 01.md", "Notes/Note 02.md"]}
page.goto(base + "/connections/obsidian")
page.get_by_role("button", name="Recent activity").click()
check(page.locator("dialog li").all_inner_texts() == ["09:00:02 Brought in: Meeting, 1 page", "09:00:01 Sent: Garden plan.md"], "Recent activity opens the log, newest first")
page.locator("dialog").get_by_role("button", name="Close").click()
page.get_by_role("button", name="Show what would be removed").click()
check(page.locator("dialog li").all_inner_texts() == ["Notes/Note 01.md", "Notes/Note 02.md", "and 10 more"], "the waiting removals are listed in a dialog")
page.locator("dialog").get_by_role("button", name="Close").click()
vault["status"]["log"] = []
del vault["status"]["waiting"]
page.get_by_role("switch", name="Show the vault under Import files").click()
page.wait_for_timeout(300)
check(actions and actions[-1] == {"on": True}, "the vault under Import files is a switch on the Obsidian page")
shot("obsidian-settings")
page.locator(".ob-nav", has_text="Notes and notebooks").click()
page.wait_for_url("**/connections/obsidian/notes", timeout=15000)
page.wait_for_selector("text=Text size", timeout=15000)
check(page.get_by_role("heading", name="Sent notes").count() == 0 and page.get_by_role("searchbox", name="Find a note").count() == 0, "the web ui lists no sent notes: sending happens on the reMarkable and in Obsidian")
vault["switch"] = {"token": False, "lastAsked": None}
page.goto(base + "/connections/obsidian/switch")
# Send to vault through the tablet link: one row, one line pointing to Devices while no tablet is linked
tap = page.locator(".ob-group", has_text="On the tablet")
tap.wait_for(timeout=15000)
check("Link the tablet in Devices" in tap.inner_text() and tap.get_by_role("button").count() == 0, "with no linked tablet, Send to vault says to link one in Devices")
# a linked tablet: one Install button, then its version once installed
linked = {"device": "RM03B0000000000", "linked": True, "unpaired": False, "current": True, "version": "3.29.1.0", "product": "reMarkable Paper Pro Move", "tripletap": "", "obsidian": "", "paprika": "", "pairing": None, "pairExpired": False}
page.route("**/ui/api/tablets", lambda r: r.fulfill(status=200, content_type="application/json", body=json.dumps({"links": [linked]})))
page.reload()
tap.get_by_role("button", name="Install").wait_for(timeout=15000)
check(tap.locator(".ob-row").count() == 1 and "More menu" in tap.inner_text(), "a linked tablet gets one row with a short why and one Install button")
pinned = page.evaluate("() => document.querySelector('a[href*=\"/MaymiPR/rMObsidian/\"]').href.split('/')[5].slice(0, 8)")
linked["pieces"] = {"obsidian": {"state": "none", "pinned": pinned}}
page.reload()
tap.locator(".mark.bad", has_text="Not installed").wait_for(timeout=15000)
check(tap.get_by_role("button", name="Install").count() == 1 and "More menu" in tap.inner_text(), "not installed: Not installed in red, the short why and Install")
linked["pieces"] = {"obsidian": {"state": "current", "installed": pinned, "pinned": pinned}}
page.reload()
tap.locator(".mark.good", has_text="Installed").wait_for(timeout=15000)
check(tap.locator("button.quiet", has_text="Reinstall").count() == 1 and tap.get_by_role("button").count() == 1 and ("Version %s." % pinned) in tap.inner_text(), "once installed: Installed in green, its version and a quiet Reinstall, always one click away: %s" % pinned)
# the tablet's config.qml checked: a refused token is red with Repair in place of Reinstall
linked["configs"] = {"rmobsidian": {"state": "refused"}}
page.reload()
tap.locator(".mark.bad", has_text="Token refused").wait_for(timeout=15000)
check(tap.get_by_role("button", name="Repair").count() == 1 and tap.get_by_role("button", name="Reinstall").count() == 0, "a refused token: Token refused in red, and Repair")
linked["configs"] = {"rmobsidian": {"state": "ok"}}
page.reload()
tap.locator(".mark.good", has_text="Connected").wait_for(timeout=15000)
check(True, "a token the server accepts: Connected in green")
linked.pop("configs")
linked["pieces"] = {"obsidian": {"state": "update", "installed": "7e2981fb", "pinned": pinned}}
page.reload()
tap.locator(".mark.warn", has_text="Update").wait_for(timeout=15000)
check(("7e2981fb to %s." % pinned) in tap.inner_text() and tap.get_by_role("button", name="Update").count() == 1, "an older version: Update in yellow, what is there, what this server has, and Update")
page.goto(base + "/connections")
conn("Obsidian").locator(".k-tag", has_text="Update").wait_for(timeout=15000)
check(True, "the Obsidian row in Connections says an update waits")
page.go_back()
# changed by hand: Reinstall asks first, and only then replaces it
linked["pieces"] = {"obsidian": {"state": "changed", "pinned": pinned}}
asked_install = []
def answer_install(r):
    asked_install.append(r.request.url)
    r.fulfill(status=200, content_type="application/json", body=json.dumps({"obsidian": pinned, "mods": True}))
page.route("**/actions/install-obsidian*", answer_install)
page.reload()
tap.locator(".mark.warn", has_text="Changed").wait_for(timeout=15000)
tap.get_by_role("button", name="Reinstall").click()
page.locator("dialog").get_by_role("button", name="Cancel").click()
check(asked_install == [], "Reinstall asks before it replaces what was changed on the tablet")
tap.get_by_role("button", name="Reinstall").click()
page.locator("dialog").get_by_role("button", name="Reinstall").click()
page.wait_for_timeout(500)
check(len(asked_install) == 1 and asked_install[0].endswith("?replace=true"), "Reinstall replaces it once confirmed: %s" % asked_install)
page.unroute("**/actions/install-obsidian*")
page.unroute("**/ui/api/tablets")
page.unroute("**/ui/api/obsidian/import-files")
page.unroute("**/ui/api/obsidian/action")
page.unroute("**/ui/api/obsidian")
page.goto(base + "/connections")

# Paprika: connected with the account's login (run.sh points the server at fake_paprika.py), then its page
# gives the app on the reMarkable its settings file
add("Paprika")
check(page.locator("input[name=name]").count() == 0 and page.locator("input[name=paprikapassword][type=password]").count() == 1, "Paprika is connected with the account's email and password")
page.locator("input[name=paprikaemail]").fill("cook@example.com")
page.locator("input[name=paprikapassword]").fill("not-the-password")
page.get_by_role("button", name="Connect", exact=True).click()
try:
    page.wait_for_selector(".k-result.failed:has-text('Paprika refused')", timeout=15000)
    check(True, "a login Paprika refuses says so and is not kept")
except Exception:
    check(False, "a login Paprika refuses says so: " + " | ".join(page.locator(".k-result").all_inner_texts()))
page.locator("input[name=paprikapassword]").fill("CHANGE_ME_e2e_only")
page.get_by_role("button", name="Try again").click()
page.wait_for_url("**/connections/paprika", timeout=30000)
page.wait_for_selector(".ob-status.ok", timeout=30000)
chips = page.locator(".ob-chips").inner_text()
check("2 in the pantry" in chips and "1 to buy on Groceries" in chips, "the Paprika page reports what it read: " + chips.replace("\n", ", "))
shot("paprika")
# the front page: the login in one Settings box, then folder rows for the app and Advanced
check(page.locator(".page details, .page summary, .page [aria-expanded]").count() == 0, "nothing on the page folds")
check([h.strip() for h in page.locator(".ob-group > h2").all_inner_texts()] == ["Settings"], "the everyday settings are one box named Settings")
check([t.strip() for t in page.locator(".ob-nav strong").all_inner_texts()] == ["The app on the reMarkable", "Advanced"], "the app and Advanced are folder rows")
check("Not set up yet" in page.locator(".ob-nav", has_text="The app on the reMarkable").inner_text(), "the app's row says it is not set up")
check(page.locator(".ob-row small", has_text="cook@example.com").inner_text().strip() == "cook@example.com", "a setting says itself in one line")
check(page.get_by_role("switch").count() == 0 and page.locator("input[name=paprikafolder]").count() == 0 and not re.search(r"\bpen\b|handwrit", page.locator(".page").inner_text()), "the page offers neither a document in the library nor anything about handwriting")
page.locator(".ob-nav", has_text="The app on the reMarkable").click()
page.wait_for_url("**/connections/paprika/app", timeout=15000)
guide = page.locator("section.ig-guide")
tap = page.locator(".ob-group", has_text="On the tablet")
tap.wait_for(timeout=15000)
check("rMPaprika app" in tap.inner_text() and "Link the tablet in Devices" in tap.inner_text(), "the app's page offers it through the tablet link, and says to link a tablet in Devices first")
check("Not set up yet" in guide.locator(".ig-group-state").inner_text(), "the guide says the app is not set up")
check([s.strip() for s in guide.locator(".ig-step > .ig-step-body > strong").all_inner_texts()] == ["Download the app", "Download config.qml", "Copy both to the reMarkable", "Open the app"], "the app is set up in four steps")
app = guide.get_by_role("link", name="Download rMPaprika")
check("/MaymiPR/rMPaprika/releases/download/" in app.get_attribute("href") and app.get_attribute("href").endswith("-remarkable.zip"), "the app is offered from the release this server is made for")
with page.expect_download() as saved:
    page.get_by_role("button", name="Download config.qml").click()
qml = open(saved.value.path(), encoding="utf-8").read()
token = page.locator("pre[aria-label=Token]").inner_text().strip()
check(len(token) == 40 and ('property string token: "%s"' % token) in qml and ('property string url: "%s/paprika"' % base) in qml, "config.qml for the app is downloaded, with this server's address and a token shown once")
commands = page.inner_text("pre[aria-label=Commands]")
check(commands.startswith("tar -xf "), "the Paprika commands start with the command itself")
check("Paprika in the sidebar" in guide.inner_text(), "the guide names both ways to open the app: AppLoad and the sidebar entry")
check("scp config.qml root@10.11.99.1:/home/root/.config/rmpaprika/config.qml" in commands and "scp -r rmpaprika root@10.11.99.1:/home/root/xovi/exthome/appload/" in commands, "the page gives the commands that put the app and its config.qml on the reMarkable")
check(guide.locator(".ig-step.is-done").count() == 1, "the step is marked done once a token is made")
state = page.request.get(base + "/paprika/api/state", headers={"Authorization": "Bearer " + token})
check(state.ok and [s["key"] for s in state.json()["sections"]] == ["pantry", "L1"], "the app's token opens the app's api")
check(page.request.get(base + "/paprika/api/state", headers={"Authorization": "Bearer " + "x" * 40}).status == 401, "another token does not")
added = page.request.post(base + "/paprika/api/add", headers={"Authorization": "Bearer " + token}, data={"list": "pantry", "name": "Olives"})
check(added.ok and "Olives" in [i["text"] for g in added.json()["state"]["sections"][0]["groups"] for i in g["items"]], "an item typed in the app goes into the pantry")
page.goto(base + "/connections/paprika/advanced")
page.wait_for_selector("h1:has-text('Advanced')", timeout=15000)
check(page.locator(".ob-group select").count() == 0, "the paces are shown at once, not in dropdowns")
page.get_by_role("radiogroup", name="While the app is closed").get_by_role("radio", name="Never").click()
page.wait_for_selector("text=Saved", timeout=15000)
page.reload()
page.wait_for_selector("h1:has-text('Advanced')", timeout=30000)
check(page.get_by_role("radiogroup", name="While the app is closed").get_by_role("radio", name="Never").get_attribute("aria-checked") == "true", "the pace is kept")
# the app asked with its token just now: the guide is one line, marked done, and its steps open in a dialog
page.goto(base + "/connections/paprika/app")
page.wait_for_selector("section.ig-guide", timeout=30000)
guide = page.locator("section.ig-guide")
check("is-done" in guide.get_attribute("class") and "Works" in guide.inner_text() and guide.locator(".ig-step").count() == 0, "once the app has asked, the guide is one line marked done")
guide.get_by_role("button", name="Steps").click()
check(page.locator("dialog .ig-step").count() == 4 and page.locator("dialog").get_by_role("button", name="Make a new token").count() == 1, "its steps open in a dialog, where a token that exists is only replaced")
page.locator("dialog").get_by_role("button", name="Close").click()
shot("paprika-app")
page.goto(base + "/connections")
page.wait_for_selector(".cn-list [data-kind=paprika]", timeout=15000)
pk = page.locator(".cn-list [data-kind=paprika]")
check("cook@example.com" in pk.inner_text() and pk.locator(".k-dot.ok").count() == 1 and "On" in pk.inner_text() and "running" not in pk.inner_text().lower(),
      "Connections lists Paprika with its account and how it is doing, a dot and a word: " + pk.inner_text())
pk.click()
page.wait_for_url("**/connections/paprika", timeout=15000)
page.locator(".ob-nav", has_text="Advanced").click()
page.get_by_role("button", name="Disconnect").click()
page.locator("dialog").get_by_role("button", name="Disconnect").click()
page.wait_for_url("**/connections", timeout=15000)
page.wait_for_selector("text=No connections yet", timeout=15000)
check(page.request.get(base + "/paprika/api/state", headers={"Authorization": "Bearer " + token}).status == 401, "disconnecting ends the app's token")

# the package manager: added from Integrations; with a linked tablet (answered here) its folders list Vellum's
# packages, each in one of four states, and an install shows what it brings before it runs
add("Mods")
page.get_by_role("button", name="Add mods").click()
page.wait_for_url("**/mods", timeout=15000)
page.wait_for_selector("text=No linked tablet", timeout=15000)
check(True, "mods are added from Connections and asks for a linked tablet first")
mods_over = {"added": True, "autoCheck": True, "checkedAt": "2026-12-17T00:00:00Z", "checkError": "", "packages": 704,
             "tablets": [{"device": "RM03B0000000000", "name": "Move", "model": "Chiappa", "readAt": "", "vellum": True, "upgrades": 1}]}
def mods_row(name, state, installed=""):
    return {"name": name, "description": name + " for the tablet", "version": "2.0-r0", "installed": installed, "state": state, "license": "MIT",
            "url": "", "size": 1, "needs": ["xovi"] if name == "appload" else [], "notWith": [], "fits": True, "why": "", "chosen": True, "kept": False,
            "categories": ["launchers"] if name == "appload" else ["utilities"], "downloads": 40, "added": 1765000000, "framework": name == "xovi",
            "author": "dev-b" if name in ("xovi", "tripletap") else "dev-a", "status": "maintained", "released": "2026-11-17T22:59:31Z", "firstReleased": "2026-01-27T18:18:23Z", "downloadsAll": 900}
convert_row = {**mods_row("homecloud-converter", "none"), "source": "homecloud", "title": "Convert", "description": "Turns a PDF into a notebook", "license": "", "version": "", "categories": [], "needs": ["xovi", "qt-resource-rebuilder"]}
mods_tab = {"device": "RM03B0000000000", "model": "Paper Pro Move", "os": "3.29.1.0", "osver": "3.29.1.0", "vellum": True, "reenable": "unneeded", "readAt": "",
            "error": "", "busy": False, "rows": [mods_row("appload", "none"), mods_row("xovi", "installed", "2.0-r0"), mods_row("tailscale", "update", "1.0-r0"), mods_row("tripletap", "changed", "2.0-r0"), convert_row,
                     {**mods_row("old-mod", "none"), "fits": False, "why": "needs software before 3.29", "status": "unmaintained", "categories": ["fixes"]}], "starred": []}
mods_plan = {"steps": [{"verb": "add", "name": "xovi-extensions", "to": "19.0.1-r1", "why": "appload needs it"}, {"verb": "add", "name": "appload", "to": "2.0-r0"}], "problems": [], "notes": []}
mods_selection = {**mods_plan, "vellum": ["appload"], "offerTripletap": True,
                  "items": []}
mods_ran, mods_offers, link_ran, mods_stars, mods_queued, mods_previews = [], [], [], [], [], []
mods_held = {"ok": False, "changed": [], "lines": [], "ui": "running",
             "error": "Removed xovi. The tablet's interface was started 2 times in the last 10 minutes, and Vellum may start it again, so the tablet holds it back: try again in 7 minutes.",
             "held": {"verb": "remove", "names": ["tripletap"], "seconds": 401, "exact": True, "queueable": True}}
def answer_mods(r):
    u = r.request.url.split("/ui/api/mods")[1]
    if u.startswith("/stars/"):
        mods_stars.append((u, json.loads(r.request.post_data)["starred"]))
        body = {"starred": ["appload"]}
    elif u.endswith("/selection"):
        body = mods_selection
    elif u.endswith("/offer"):
        mods_offers.append(json.loads(r.request.post_data)["tripletap"])
        body = {"answered": True}
    elif "/queue" in u:
        mods_queued.append((r.request.method, u, json.loads(r.request.post_data) if r.request.post_data else None))
        mods_tab["queued"] = {"verb": "remove", "names": ["tripletap"], "at": "2026-12-18T14:32:00Z"} if r.request.method == "PUT" else None
        body = mods_tab["queued"] or {"cancelled": True}
    elif r.request.method == "POST" and "/remove/" in u:
        mods_ran.append(u)
        body = mods_held
    elif r.request.method == "GET" and u.endswith("/upgrade/all"):
        body = {"steps": [{"verb": "upgrade", "name": "tailscale", "from": "1.0-r0", "to": "2.0-r0"}], "problems": [], "notes": []}
    elif r.request.method == "GET" and "/remove/" in u:
        body = {"steps": [{"verb": "remove", "name": "xovi", "from": "2.0-r0"}, {"verb": "remove", "name": "tripletap", "from": "2.0-r0"}], "problems": [], "notes": []}
    elif r.request.method == "POST" and u.startswith("/tablets/"):
        mods_ran.append(u)
        body = {"ok": True, "changed": [], "restart": True, "lines": []}
    elif u.startswith("/tablets/") and "/add/" in u:
        body = mods_plan
    elif "/packages/appload/readme" in u:
        mods_previews.append("readme")
        body = {"html": "<h3>appload</h3><p>Opens apps.</p><img src=\"/ui/api/mods/tablets/RM03B0000000000/packages/appload/readme/pictures/0\" alt=\"the menu\" loading=\"lazy\">",
                "link": "https://raw.githubusercontent.com/example/appload/0123abcd/README.md"}
    elif "/packages/" in u:
        mods_previews.append(u.rsplit("/", 1)[1])
        body = {"name": "appload", "maintainer": "Example Keeper", "donate": "https://example.com/give",
                "readme": {"shown": True, "link": "https://raw.githubusercontent.com/example/appload/0123abcd/README.md"}, "changelog": {"shown": False, "link": "https://example.com/CHANGES"}, "versions": [
            {"version": "2.0-r0", "os": "3.28 or later and before 3.30", "models": [], "notModels": [], "size": 1, "built": 1, "fits": True, "why": ""},
            {"version": "1.0-r0", "os": "before 3.28", "models": ["Paper Pro"], "notModels": [], "size": 1, "built": 1, "fits": False, "why": "needs software before 3.28; the tablet has 3.29.1.0"}]}
    elif u.startswith("/tablets/"):
        body = mods_tab
    else:
        body = mods_over
    r.fulfill(status=200, content_type="application/json", body=json.dumps(body))
page.route("**/ui/api/mods**", answer_mods)
page.route("**/actions/install-*", lambda r: (link_ran.append(r.request.url.rsplit("/", 1)[1]), r.fulfill(status=200, content_type="application/json", body="{}")))
page.goto(base + "/mods")
page.locator(".ob-nav", has_text="Discover").click()
page.wait_for_url("**/mods/discover", timeout=15000)
# Discover opens on the Overview: Vellum's popular and new packages not on the tablet; this server's own pieces
# are on the tablet's page, not here
page.wait_for_selector(".mods-section", timeout=15000)
popular = page.locator("section[aria-label='Popular this month']").inner_text()
check("appload" in popular and "tailscale" not in popular and page.locator("section[aria-label='Home cloud']").count() == 0 and page.locator(".ob-row", has_text="Convert").count() == 0,
      "the Overview lists the popular packages not on the tablet, and no Home cloud piece")
shot("mods-overview")
page.locator("section[aria-label='Popular this month']").get_by_role("button", name="Star appload").click()
page.wait_for_selector("button[aria-label='Unstar appload']", timeout=15000)
page.locator(".mods-filters").get_by_role("button", name="Starred", exact=True).click()
page.wait_for_url("**/mods/discover?filter=starred", timeout=15000)
check(mods_stars == [("/stars/appload", True)] and page.locator(".ob-row").count() == 1 and "appload" in page.locator(".ob-row").inner_text(),
      "a star is kept on the server and the Starred filter lists it: %s" % mods_stars)
page.locator(".mods-filters").get_by_role("button", name="All", exact=True).click()
page.wait_for_selector(".ob-row:has-text('tripletap')", timeout=15000)
marks = {n: page.locator(".ob-row", has_text=n + " for the tablet").locator(".mark").inner_text() for n in ["appload", "xovi", "tailscale", "tripletap"]}
check(marks == {"appload": "Not installed", "xovi": "Installed", "tailscale": "Update available", "tripletap": "Changed on the tablet"}, "Discover marks each package with its state in a word: %s" % marks)
shot("mods-discover")
# All is narrowed: what does not fit this tablet or is no longer kept up is hidden until asked for; the order and a
# developer from Vellum's metadata
tools = page.locator(".mods-tools")
check(page.locator(".ob-row", has_text="old-mod").count() == 0, "a package that does not fit the tablet is hidden in All")
tools.get_by_label("Only what fits this tablet").uncheck()
tools.get_by_label("Hide unmaintained").uncheck()
page.wait_for_selector(".ob-row:has-text('old-mod')", timeout=15000)
check("Unmaintained." in page.locator(".ob-row", has_text="old-mod").inner_text() and page.locator(".ob-row .ob-row-text strong").last.inner_text() == "old-mod",
      "unticked, it shows, marked, after what fits")
tools.get_by_label("Only what fits this tablet").check()
tools.get_by_label("Order").select_option("name")
names = page.locator(".ob-row .ob-row-text strong").all_inner_texts()
check(names == sorted(names, key=str.lower), "Order by name sorts the list: %s" % names)
tools.get_by_label("Developer").select_option("dev-b")
page.wait_for_url("**/mods/discover?filter=dev:dev-b", timeout=15000)
check(page.locator(".ob-row").count() == 2 and "By dev-b" in page.locator(".mods-filters").inner_text() and "By dev-b." in page.locator(".ob-row").first.inner_text(),
      "a developer's filter lists their packages, with a chip")
page.locator(".mods-filters").get_by_role("button", name="All", exact=True).click()
# the filters: no Home cloud one, a category lists Vellum's packages in it
check(page.locator(".mods-filters").get_by_role("button", name="Home cloud", exact=True).count() == 0, "Mods have no Home cloud filter: Vellum's packages only")
page.locator(".mods-filters").get_by_role("button", name="Launchers", exact=True).click()
check(page.locator(".ob-row").count() == 1 and "appload" in page.locator(".ob-row").inner_text(), "a category filter lists Vellum's packages in it")
page.locator(".mods-filters").get_by_role("button", name="All", exact=True).click()
# the star and the box to choose come before the name; the name opens the package's preview
first = page.locator(".ob-row", has_text="appload for the tablet")
check(first.evaluate("e => e.firstElementChild.classList.contains('state-lead') && !!e.firstElementChild.querySelector('.mods-star') && !!e.firstElementChild.querySelector('.mods-pick')"),
      "the star and the box to choose sit to the left of the name")
elsewhere = []
def note_elsewhere(q):
    if not q.url.startswith(base):
        elsewhere.append(q.url)
page.on("request", note_elsewhere)
page.route("**/packages/appload/readme/pictures/*", lambda r: r.fulfill(status=200, content_type="image/png", body=base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=")))
first.get_by_role("button", name="About appload").click()
page.wait_for_selector("dialog[open] .mods-readme img", timeout=15000)
sheet = page.locator("dialog[open]")
readme = sheet.locator(".mods-readme")
check(mods_previews == ["appload", "readme"] and "Opens apps." in readme.inner_text() and readme.locator("img").get_attribute("src").startswith("/ui/api/mods/")
      and sheet.get_by_role("tab", name="Readme").get_attribute("aria-selected") == "true",
      "the preview opens on the README, read by the server, its picture shown through this server: %s" % mods_previews)
sheet.get_by_role("tab", name="Changelog").click()
check(sheet.get_by_role("link", name="example.com").get_attribute("href") == "https://example.com/CHANGES" and mods_previews == ["appload", "readme"],
      "a changelog kept elsewhere is only a link, and nothing is fetched for it")
sheet.get_by_role("tab", name="About").click()
page.wait_for_selector("dialog[open] table[aria-label='Versions'] tbody tr", timeout=15000)
about = sheet.inner_text()
check("Fits this tablet" in about and "Example Keeper" in about and "MIT" in about and sheet.locator("table[aria-label='Versions'] tbody tr").count() == 2
      and "3.28 or later and before 3.30" in about and "needs software before 3.28" in about and "Paper Pro" in about,
      "a package's preview says whether it fits, who keeps it, its licence, and each version with the software and tablets it needs: %s" % about)
give = sheet.get_by_role("link", name="Support the developer")
check(give.get_attribute("href") == "https://example.com/give" and give.get_attribute("rel") == "noopener noreferrer" and elsewhere == [],
      "the preview links to the developer's page in a new tab, and the browser asked no other host: %s" % elsewhere)
check(sheet.get_by_role("button", name="Install").count() == 1, "a package that fits and is not on the tablet can be installed from its preview")
sheet.get_by_role("button", name="Close").click()
page.wait_for_selector("dialog[open]", state="detached", timeout=15000)
page.unroute("**/packages/appload/readme/pictures/*")
page.remove_listener("request", note_elsewhere)
# several chosen install in one plan: Vellum's packages, what the pieces need, then the pieces
page.get_by_label("Choose appload").check()
check("1 to install" in page.locator(".mods-apply").inner_text(), "the chosen packages gather in a bar with Install")
page.locator(".mods-apply").get_by_role("button", name="Install").click()
page.wait_for_selector("dialog .mods-plan", timeout=15000)
dialog = page.locator("dialog").inner_text()
check("Installs xovi-extensions" in dialog and "appload needs it" in dialog and page.get_by_label("Also install triple-tap").is_checked() and mods_ran == [] and link_ran == [],
      "an install shows the dependencies it brings and offers triple-tap, ticked, and nothing runs before it is confirmed")
# the line says whether the interface restarts: triple-tap does; a package that needs no xovi leaves it running
check("The tablet's interface restarts to load them." in dialog, "with triple-tap, the interface restarts")
page.get_by_label("Also install triple-tap").uncheck()
check("The interface keeps running." in page.locator("dialog").inner_text(), "a plan whose packages do not load into the interface keeps it running")
page.get_by_label("Also install triple-tap").check()
page.locator("dialog").get_by_role("button", name="Install").click()
page.wait_for_selector("dialog >> text=Installed appload, Triple-tap.", timeout=15000)
check("The tablet's interface was started again." in page.locator("dialog").inner_text(), "the dialog says what was installed and what became of the interface")
page.locator("dialog").get_by_role("button", name="Close").click()
page.wait_for_selector("dialog", state="detached", timeout=15000)
check(mods_ran == ["/tablets/RM03B0000000000/add/appload?confirmed=add"] and link_ran == ["install-tripletap"] and mods_offers == [True],
      "confirmed, Vellum's package installs first, then triple-tap: %s %s %s" % (mods_ran, link_ran, mods_offers))
page.unroute("**/actions/install-*")
page.goto(base + "/mods/upgrades")
page.wait_for_selector(".ob-row:has-text('tailscale')", timeout=15000)
check(page.locator(".ob-row").count() == 1 and page.locator(".ob-row").get_by_role("button", name="Upgrade").count() == 1, "Upgrades lists only what has an update")
# Update all: one confirmation naming each package and its versions, one run
page.locator(".mods-all").get_by_role("button", name="Update all").click()
page.wait_for_selector("dialog .mods-plan", timeout=15000)
check("Update all?" in page.locator("dialog").inner_text() and "Upgrades tailscale 1.0-r0 to 2.0-r0" in page.locator("dialog .mods-plan").inner_text(), "Update all names each package with its versions before it runs")
page.locator("dialog").get_by_role("button", name="Update all").click()
page.wait_for_selector("dialog", state="detached", timeout=15000)
check(mods_ran[-1] == "/tablets/RM03B0000000000/upgrade/all?confirmed=upgrade", "confirmed, Update all runs once: %s" % mods_ran[-1])
page.goto(base + "/integrations/mods/installed")
page.wait_for_url("**/mods/discover?filter=installed", timeout=15000)
page.wait_for_selector(".ob-row:has-text('xovi')", timeout=15000)
check(page.locator(".ob-row").count() == 3 and page.get_by_role("button", name="Remove").count() == 3, "Installed is a filter of Discover: what the tablet has, each with Remove")
# several removals: chosen with their boxes, one confirmation that names them, one run; the tablet's start guard holds
# the rest back, the dialog says when, and Run it then waits on the server until it is cancelled
page.get_by_label("Choose xovi for removal").check()
page.get_by_label("Choose tripletap for removal").check()
check("2 to remove" in page.locator(".mods-apply").inner_text(), "packages chosen for removal gather in the bar")
page.locator(".mods-apply").get_by_role("button", name="Remove").click()
page.wait_for_selector("dialog .mods-plan", timeout=15000)
dialog = page.locator("dialog").inner_text()
check("Remove xovi, tripletap?" in dialog and "Removes xovi" in dialog and "Removes tripletap" in dialog and mods_ran[-1:] != ["remove"], "one confirmation names every package it removes")
page.locator("dialog").get_by_role("button", name="Remove", exact=True).click()
page.wait_for_selector("dialog >> text=try again in 7 minutes", timeout=15000)
check(mods_ran[-1] == "/tablets/RM03B0000000000/remove/xovi%2Ctripletap?confirmed=remove", "confirmed, the removals run as one action: %s" % mods_ran[-1])
check(re.search(r"Run it then runs tripletap at \d{1,2}:\d\d", page.locator("dialog").inner_text()) and "interface stops then" in page.locator("dialog").inner_text(),
      "the dialog says when Run it then runs, and that the interface stops then")
page.locator("dialog").get_by_role("button", name="Run it then").click()
page.wait_for_selector(".mods-queued", timeout=15000)
check(mods_queued == [("PUT", "/tablets/RM03B0000000000/queue?confirmed=remove", {"verb": "remove", "names": ["tripletap"], "seconds": 401})] and re.search(r"Remove tripletap runs at \d{1,2}:\d\d\D{0,4}: the tablet's interface stops then", page.locator(".mods-queued").inner_text()),
      "Run it then queues what is left on the server, and the page says when it runs: %s" % mods_queued)
page.locator(".mods-queued").get_by_role("button", name="Cancel").click()
page.wait_for_selector(".mods-queued", state="detached", timeout=15000)
check(mods_queued[-1][:2] == ("DELETE", "/tablets/RM03B0000000000/queue"), "Cancel drops the waiting action")
# a tablet whose link cannot wait for its guard: only when to try again, no Run it then
mods_held["held"]["queueable"] = False
page.get_by_label("Choose xovi for removal").check()
page.get_by_label("Choose tripletap for removal").check()
page.locator(".mods-apply").get_by_role("button", name="Remove").click()
page.wait_for_selector("dialog .mods-plan", timeout=15000)
page.locator("dialog").get_by_role("button", name="Remove", exact=True).click()
page.wait_for_selector("text=try again in 7 minutes", timeout=15000)
check(page.get_by_role("button", name="Run it then").count() == 0 and len([q for q in mods_queued if q[0] == "PUT"]) == 1,
      "without a guard the server trusts, the page only says when to try again")
page.unroute("**/ui/api/mods**")
page.goto(base + "/mods")
page.get_by_role("button", name="Remove").click()
page.locator("dialog").get_by_role("button", name="Remove").click()
page.wait_for_url("**/connections", timeout=15000)
page.wait_for_selector("text=No connections yet", timeout=15000)
check(True, "mods are removed again")
