#!/usr/bin/env python3
"""Drives the real web ui in headless Chrome against a running server.

    ui.py http://localhost:3931 [screenshot-dir]

Expects the admin account test / testpass (first login on an empty data directory creates it)
and a document named "paper" uploaded beforehand (see run.sh). Needs `pip install playwright`
and a Chrome/Chromium on the machine.
"""
import base64
import hashlib
import json
import os
import re
import sys
import time
import urllib.parse
from playwright.sync_api import sync_playwright

base = sys.argv[1].rstrip("/")
# the web ui's own header, for requests the test sends beside the page (the server takes a change signed in by the
# cookie only with it or with JSON)
OWN_PAGE = {"X-RM-Request": "test"}
shots = sys.argv[2] if len(sys.argv) > 2 else None
problems = []


def check(cond, what):
    print(("ok   " if cond else "FAIL ") + what)
    if not cond:
        problems.append(what)


with sync_playwright() as p:
    browser = p.chromium.launch(channel="chrome", headless=True, args=["--no-sandbox"])
    page = browser.new_page(viewport={"width": 1280, "height": 800})
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    bad = []
    page.on("response", lambda r: bad.append("%d %s" % (r.status, r.url)) if r.status >= 400 else None)

    def shot(name):
        if shots:
            page.wait_for_timeout(300)
            page.screenshot(path="%s/%s.png" % (shots, name))

    def row(name):
        return page.locator("tr", has_text=name).first

    def kind(name):
        # the kinds are a dropdown; one that needs setup first says so after its name
        page.locator("dialog button[name=provider]").click()
        page.locator("dialog [role=listbox] [role=option]").filter(has_text=re.compile("^" + re.escape(name) + r"( \(needs setup\))?$")).click()

    def row_action(name, action):
        row(name).get_by_role("button", name="Actions for " + name).click()
        page.get_by_role("menuitem", name=action, exact=True).click()

    # a server with no account yet asks for the first one (the answer is faked: run.sh made the account already)
    page.route("**/ui/api/setup", lambda r: r.fulfill(status=200, content_type="application/json", body='{"needs_account": true}'))
    page.goto(base + "/")
    page.wait_for_selector("text=Create your account", timeout=15000)
    check(page.locator("input[type=password]").count() == 2, "with no account the page asks for the password twice")
    page.locator("#username").fill("Admin Test")
    check(page.locator("text=Your account name will be").is_visible() and page.locator(".field-hint strong").inner_text() == "AdminTest", "the page shows the account name as it is saved")
    check(page.locator("#address[type=email]").count() == 1, "the page asks for an email address too")
    check(page.locator("#setup-code").count() == 1 and "setup code" in page.locator(".login").inner_text(), "the page asks for the setup code from the log")
    page.locator("#password").fill("one")
    page.locator("#password-again").fill("two")
    check(page.locator("text=The passwords are not the same.").is_visible() and page.locator("button[type=submit]").is_disabled(), "different passwords can't create the account")
    check(page.locator("button[type=submit]").inner_text() == "Create account", "the button says Create account")
    shot("first-account")
    page.unroute("**/ui/api/setup")
    page.goto(base + "/")
    page.wait_for_selector("input[type=password]", timeout=15000)
    check(page.locator("text=Create your account").count() == 0 and page.locator("input[type=password]").count() == 1, "with an account the page signs in")
    check(True, "unauthenticated visit lands on the sign-in form")
    check(page.locator(".login h1 svg.logo").count() == 1, "the sign-in form shows the logo next to the name")
    shot("login")
    page.locator("input").first.fill("test")
    page.locator("input[type=password]").fill("testpass")
    page.locator("button[type=submit]").click()
    page.wait_for_url("**/tablet/*", timeout=15000)
    check(page.locator(".places a.on").inner_text() == "Tablet", "sign-in from the start page lands on the tablet, the first of the four places")
    page.locator(".places").get_by_role("link", name="Documents").click()
    page.wait_for_selector("text=My files", timeout=15000)
    stored = page.evaluate("() => JSON.stringify(Object.assign({}, localStorage))")
    check(page.evaluate("() => !!localStorage.getItem('currentUser')") and "eyJ" not in stored and "authToken" not in stored,
          "sign-in keeps who signed in but no token in the page: %s" % stored[:200])
    check("/documents" in page.url, "Documents in the top bar opens the documents")
    page.wait_for_selector(".top .brand svg.logo", timeout=15000)
    check(page.locator(".top .brand svg.logo").is_visible(), "the logo is next to the name at the top left")
    check(page.locator(".top .places a").all_inner_texts() == ["Tablet", "Documents", "Connections", "Settings"] and page.locator(".places a.on").inner_text() == "Documents",
          "the top bar has the four places, with Documents open: %s" % page.locator(".top .places a").all_inner_texts())
    check(page.locator(".doc-tabs a").all_inner_texts() == ["My files", "Archive", "Trash", "Activity"], "the documents have their own tabs under the top bar")
    page.wait_for_selector(".top .server-version", timeout=15000)
    check(re.match(r"\d+\.\d+\.\d+", page.inner_text(".top .server-version").strip()) is not None, "the top bar shows which server version runs")
    up = page.locator(".top .server-line .server-dot.up")
    check(up.count() == 1 and "The server is up" in (up.get_attribute("aria-label") or ""), "a green dot before the version says the server is up")

    page.wait_for_selector("tr:has-text('paper')", timeout=15000)
    check(True, "document list shows the uploaded document")
    check(page.locator("tr", has_text="Books").count() > 0, "document list shows the folder")
    cells = page.locator("tr", has_text="Books").locator("td.num")
    held, weight = cells.nth(0).inner_text().strip(), cells.nth(1).inner_text().strip()
    check(re.match(r"^(Empty|\d+ files?)$", held) is not None and (weight == "" if held == "Empty" else weight != ""),
          "a folder shows how many files it holds and their size in two columns: %r %r" % (held, weight))
    check(page.get_by_role("button", name="Files").count() == 1 and page.get_by_role("button", name="Size").count() == 1, "Files and Size are both sortable")
    more = page.locator("tr", has_text="Books").locator("svg.icon-more")
    check(more.count() == 1 and more.bounding_box()["width"] >= 20, "the more button is large enough to hit")
    check(page.locator(".top .server-line [class*='dot']").count() == 1, "the top bar has one dot, the server's, before the version")
    channel = page.locator(".top .server-channel")
    check(channel.count() == 0 or page.evaluate("(e) => getComputedStyle(e).whiteSpace", channel.element_handle()) == "nowrap", "the image's channel and date sit below the version on one line")
    shot("documents")

    # folders open by link, the breadcrumb leads back
    row("Books").get_by_role("link").click()
    page.wait_for_selector("text=This folder is empty", timeout=15000)
    page.get_by_role("button", name="New folder").click()
    page.locator("dialog input[type=text]").fill("Inner")
    page.get_by_role("button", name="Create folder").click()
    page.wait_for_selector("tr:has-text('Inner')", timeout=15000)
    check(True, "a folder is created inside the open folder")
    page.locator(".crumbs").get_by_role("link", name="My files").click()
    page.wait_for_selector("tr:has-text('paper')", timeout=15000)
    # a folder made at the top level is in My files, with no parent, and not in the trash
    page.get_by_role("button", name="New folder").click()
    page.locator("dialog input[type=text]").fill("Top shelf")
    page.get_by_role("button", name="Create folder").click()
    page.wait_for_selector("tr:has-text('Top shelf')", timeout=15000)
    listed = page.evaluate("async () => await (await fetch('/ui/api/documents')).json()")
    check([e["name"] for e in listed["Entries"]].count("Top shelf") == 1 and all(e["name"] != "Top shelf" for e in listed["Trash"]),
          "a folder is created at the top level, not in the trash")
    top = next(e["id"] for e in listed["Entries"] if e["name"] == "Top shelf")
    page.evaluate("async (id) => { await fetch('/ui/api/documents/' + id + '/parent', {method: 'PATCH', headers: {'content-type': 'application/json'}, body: JSON.stringify({parent: 'root'})}); }", top)
    moved = page.evaluate("async () => await (await fetch('/ui/api/documents')).json()")
    check(any(e["name"] == "Top shelf" for e in moved["Entries"]), "moving to \"root\" keeps a folder at the top level")
    page.request.delete(base + "/ui/api/documents/" + top, headers=OWN_PAGE)
    page.reload()
    page.wait_for_selector("tr:has-text('paper')", timeout=15000)

    # upload through the file chooser into the open folder
    with page.expect_file_chooser() as chooser:
        page.get_by_role("button", name="Upload").click()
    chooser.value.set_files({"name": "Chosen.pdf", "mimeType": "application/pdf", "buffer": b"%PDF-1.4 chosen"})
    page.wait_for_selector("tr:has-text('Chosen')", timeout=15000)
    check(True, "the Upload button uploads into the open folder")

    # files dragged in from the computer: onto a folder row they go into that folder, elsewhere into the open one
    drop_file = """([selector, name]) => {
        const dt = new DataTransfer();
        dt.items.add(new File(['%PDF-1.4 dropped'], name, {type: 'application/pdf'}));
        const el = selector ? [...document.querySelectorAll('tr')].find(r => r.innerText.includes(selector)) : document.querySelector('.page');
        for (const type of ['dragenter', 'dragover', 'drop'])
            el.dispatchEvent(new DragEvent(type, {bubbles: true, cancelable: true, dataTransfer: dt}));
    }"""
    page.evaluate(drop_file, ["Books", "Into-folder.pdf"])
    page.wait_for_selector("text=Uploaded 1 document to \"Books\"", timeout=15000)
    check(page.locator("tr", has_text="Into-folder").count() == 0, "a file dropped on a folder row is not put in the open folder")
    page.evaluate(drop_file, ["", "Into-open.pdf"])
    page.wait_for_selector("tr:has-text('Into-open')", timeout=15000)
    check(True, "a file dropped elsewhere goes into the open folder")
    row("Books").get_by_role("link").click()
    page.wait_for_selector("tr:has-text('Into-folder')", timeout=15000)
    check(True, "a file dropped on a folder row goes into that folder")
    page.locator(".crumbs").get_by_role("link", name="My files").click()
    page.wait_for_selector("tr:has-text('paper')", timeout=15000)

    # rename, move, search
    row_action("paper", "Rename")
    box = page.locator("dialog input[type=text]")
    box.fill("renamed in the browser")
    box.press("Enter")
    page.wait_for_selector("tr:has-text('renamed in the browser')", timeout=15000)
    check(True, "rename dialog renames the document")
    row_action("Chosen", "Move")
    page.locator("dialog label", has_text="Books").first.click()
    page.get_by_role("button", name="Move here").click()
    page.wait_for_function("() => ![...document.querySelectorAll('tr')].some(r => r.innerText.includes('Chosen'))", timeout=15000)
    check(True, "move dialog moves the document out of the list")
    page.get_by_label("Search all documents").fill("chos")
    page.wait_for_selector("tr:has-text('Chosen')", timeout=15000)
    check(page.locator("tbody tr").count() == 1, "search finds documents in other folders")
    # search looks in the text of notebooks too, and a match opens the notebook at its page
    import io, os, zipfile
    nb = "5e5e5e5e-0000-4000-8000-00000000e2e6"
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        z.writestr(nb + ".metadata", '{"visibleName": "Typed in the browser", "type": "DocumentType", "parent": ""}')
        z.writestr(nb + ".content", '{"fileType": "notebook", "formatVersion": 2, "cPages": {"pages": [{"id": "p1"}]}}')
        with open(os.path.join(os.path.dirname(__file__), "..", "fixtures", "rm6", "Bold_Heading_Bullet_Normal.rm"), "rb") as f:
            z.writestr(nb + "/p1.rm", f.read())
    page.request.post(base + "/ui/api/documents/upload", headers=OWN_PAGE, multipart={"parent": "root", "file": {"name": "Typed in the browser.rmdoc", "mimeType": "application/zip", "buffer": buf.getvalue()}})
    # the text is indexed in the background: wait until the index has it
    for _ in range(60):
        hits = page.request.get(base + "/ui/api/search?q=alphabet")
        if hits.ok and hits.json().get("documents"):
            break
        page.wait_for_timeout(500)
    page.get_by_label("Search all documents").fill("alphabet")
    page.wait_for_selector(".text-hits", timeout=15000)
    check("In the text of 1 document" in page.inner_text(".text-hits") and "Page 1" in page.inner_text(".text-hits"), "search lists the notebook whose text holds the word")
    check(page.locator(".text-hits .hit-text b").first.inner_text().lower() == "alphabet", "the match is marked in its line")
    page.locator(".text-hits .hit").first.click()
    page.wait_for_selector(".reader, .page-reader, canvas", timeout=15000)
    check("?page=1" in page.url, "a match opens the notebook at its page")
    page.goto(base + "/documents")
    page.wait_for_selector("tr:has-text('Typed in the browser')", timeout=15000)
    # uploading it again replaces it: the new copy goes in first, and only then the old one to the trash
    def choose_rmdoc():
        with page.expect_file_chooser() as chooser:
            page.get_by_role("button", name="Upload").click()
        chooser.value.set_files({"name": "Typed in the browser.rmdoc", "mimeType": "application/zip", "buffer": buf.getvalue()})
        page.locator("dialog[open]").get_by_text("goes to the trash").wait_for(timeout=15000)
    def failed_copy(route):
        # the first upload is the plain one (the server answers 409); the copy fails
        if "copy" in (route.request.post_data_buffer or b"").decode("latin-1"):
            route.fulfill(status=500, content_type="application/json", body='{"error": "disk full"}')
        else:
            route.continue_()
    page.route("**/ui/api/documents/upload", failed_copy)
    choose_rmdoc()
    page.locator("dialog[open]").get_by_role("button", name="Replace").click()
    page.wait_for_selector("text=the one in the cloud is unchanged", timeout=15000)
    page.unroute("**/ui/api/documents/upload")
    tree = page.evaluate("async () => await (await fetch('/ui/api/documents')).json()")
    check([e["id"] for e in tree["Entries"] if e["name"] == "Typed in the browser"] == [nb] and not any(e["name"] == "Typed in the browser" for e in tree.get("Trash") or []),
          "a replace whose upload fails leaves the old document where it was")
    choose_rmdoc()
    page.locator("dialog[open]").get_by_role("button", name="Replace").click()
    # the page uploads the copy and then moves the old one: wait for both before leaving the page
    for _ in range(60):
        tree = page.request.get(base + "/ui/api/documents").json()
        if any(e["id"] == nb for e in tree.get("Trash") or []) and any(e["name"] == "Typed in the browser" and e["id"] != nb for e in tree["Entries"]):
            break
        page.wait_for_timeout(250)
    check(any(e["id"] == nb for e in tree.get("Trash") or []) and any(e["name"] == "Typed in the browser" and e["id"] != nb for e in tree["Entries"]),
          "a replace uploads the new copy and moves the old document to the trash: %s" % {k: [(e.get("id", "")[:8], e.get("name")) for e in tree.get(k) or []] for k in ("Entries", "Trash")})
    page.goto(base + "/trash")
    row_action("Typed in the browser", "Delete forever")
    page.locator("dialog").get_by_role("button", name="Delete forever").click()
    page.wait_for_selector("text=The trash is empty", timeout=15000)
    page.goto(base + "/documents")
    page.wait_for_selector("tr:has-text('Typed in the browser')", timeout=15000)
    row_action("Typed in the browser", "Move to trash")
    page.wait_for_function("() => ![...document.querySelectorAll('tbody tr')].some(r => r.innerText.includes('Typed in the browser'))", timeout=15000)
    page.goto(base + "/trash")
    row_action("Typed in the browser", "Delete forever")
    page.locator("dialog").get_by_role("button", name="Delete forever").click()
    page.wait_for_selector("text=The trash is empty", timeout=15000)
    page.goto(base + "/documents")
    page.wait_for_selector("tbody tr", timeout=15000)
    # a library a device sent that the server holds back: one notice with the numbers and the two answers. Keep asks
    # nothing; Take names the numbers again before anything changes. The server's answers are stood in for here.
    check(page.locator(".held-library").count() == 0, "no notice while no library is held")
    held = {"held": {"before": 40, "after": 2, "since": "2026-01-01T00:00:00Z"}}
    held_asked = []
    def answer_held(r):
        held_asked.append((r.request.method, r.request.url.split("/ui/api/")[1]))
        if r.request.method == "POST":
            held["held"] = None
            return r.fulfill(status=200, content_type="application/json", body="{}")
        r.fulfill(status=200, content_type="application/json", body=json.dumps(held))
    page.route("**/ui/api/root/held**", answer_held)
    page.reload()
    notice = page.locator(".held-library")
    notice.wait_for(timeout=15000)
    check("A device sent a library with 2 of 40 documents. Take it, or keep the library?" in notice.inner_text(), "the notice says how many documents the sent library has: %s" % notice.inner_text())
    notice.get_by_role("button", name="Take").click()
    asks = page.locator("dialog").inner_text()
    check("from 40 documents to 2" in asks and ("POST", "root/held/allow") not in held_asked, "Take names the numbers and changes nothing before the answer: %s" % asks)
    page.locator("dialog").get_by_role("button", name="Cancel").click()
    notice.get_by_role("button", name="Keep").click()
    page.wait_for_function("() => !document.querySelector('.held-library')", timeout=15000)
    check(("POST", "root/held/keep") in held_asked and ("POST", "root/held/allow") not in held_asked, "Keep keeps the library and the notice goes: %s" % held_asked)
    held["held"] = {"before": 40, "after": 2, "since": "2026-01-01T00:00:00Z"}
    page.reload()
    notice.wait_for(timeout=15000)
    notice.get_by_role("button", name="Take").click()
    page.locator("dialog").get_by_role("button", name="Take it").click()
    page.wait_for_function("() => !document.querySelector('.held-library')", timeout=15000)
    check(("POST", "root/held/allow") in held_asked, "Take, once confirmed, takes the sent library: %s" % held_asked)
    page.unroute("**/ui/api/root/held**")
    page.wait_for_selector("tbody tr", timeout=15000)
    page.get_by_label("Search all documents").fill("")

    # the reader
    workers = []
    page.on("request", lambda r: workers.append(r.url) if "pdf.worker" in r.url else None)
    row("renamed in the browser").get_by_role("link").click()
    page.wait_for_selector(".desk canvas", timeout=20000)
    check(True, "a document opens in the reader")
    w = page.request.get(workers[0]) if workers else None
    check(w is not None and w.status == 200 and "javascript" in w.headers.get("content-type", ""),
          "the reader loads pdf.js's worker from a bundled file: %s" % workers[:1])
    shot("reader")
    page.get_by_role("link", name="Back to the folder").click()
    page.wait_for_selector("tr:has-text('renamed in the browser')", timeout=15000)

    # trash and back
    row_action("renamed in the browser", "Move to trash")
    page.wait_for_function("() => ![...document.querySelectorAll('tr')].some(r => r.innerText.includes('renamed in the browser'))", timeout=15000)
    page.locator(".doc-tabs").get_by_role("link", name="Trash").click()
    page.wait_for_selector("tr:has-text('renamed in the browser')", timeout=15000)
    check(True, "a deleted document waits in the trash")
    shot("trash")
    row_action("renamed in the browser", "Put back")
    page.wait_for_selector("text=The trash is empty", timeout=15000)
    page.locator(".doc-tabs").get_by_role("link", name="My files").click()
    page.wait_for_selector("tr:has-text('renamed in the browser')", timeout=15000)
    check(True, "Put back returns it to My files")

    # dragging a row onto a folder moves it there; onto the breadcrumb moves it back out
    row("renamed in the browser").drag_to(row("Books"))
    page.wait_for_function("() => ![...document.querySelectorAll('tr')].some(r => r.innerText.includes('renamed in the browser'))", timeout=15000)
    row("Books").get_by_role("link").click()
    page.wait_for_selector("tr:has-text('renamed in the browser')", timeout=15000)
    check(True, "a row dragged onto a folder moves into it")
    row("renamed in the browser").drag_to(page.locator(".crumbs").get_by_role("link", name="My files"))
    page.wait_for_function("() => ![...document.querySelectorAll('tr')].some(r => r.innerText.includes('renamed in the browser'))", timeout=15000)
    page.locator(".crumbs").get_by_role("link", name="My files").click()
    page.wait_for_selector("tr:has-text('renamed in the browser')", timeout=15000)
    check(True, "a row dragged onto the breadcrumb moves back out")

    # ticking a row shows the actions without moving the list
    before = row("renamed in the browser").bounding_box()["y"]
    row("renamed in the browser").locator("input[type=checkbox]").check()
    page.locator(".selection").wait_for(timeout=5000)
    check(row("renamed in the browser").bounding_box()["y"] == before, "the list stays put when a row is ticked")
    check(page.locator(".selection").bounding_box()["y"] < before, "the actions for the selection are at the top")
    shot("selection")
    row("Into-open").locator("input[type=checkbox]").check()
    got = []
    page.on("download", lambda d: got.append(d.suggested_filename))
    page.locator(".selection").get_by_role("button", name="Download").click()
    page.locator("dialog").get_by_role("button", name="PDF").click()
    for _ in range(40):
        if len(got) >= 2:
            break
        page.wait_for_timeout(250)
    check(sorted(got) == ["Into-open.pdf", "renamed in the browser.pdf"], "Download saves every ticked document: %s" % got)
    row("Into-open").locator("input[type=checkbox]").uncheck()
    row_action("Into-open", "Download")
    page.locator("dialog").get_by_role("button", name="reMarkable file").click()
    for _ in range(40):
        if len(got) >= 3:
            break
        page.wait_for_timeout(250)
    check(got[-1:] == ["Into-open.rmdoc"], "Download in the row menu asks for the format and saves it: %s" % got)
    # press and hold lifts a row: a card with its icon and name follows the pointer, and the row fades
    box = row("Into-open").locator(".name-cell span").bounding_box()
    page.mouse.move(box["x"] + 5, box["y"] + box["height"] / 2)
    page.mouse.down()
    page.wait_for_timeout(550)
    ghost = page.evaluate("""() => { const g = document.querySelector('.drag-ghost');
        return g && {text: g.innerText, icon: !!g.querySelector('svg')}; }""")
    check(bool(ghost) and ghost["icon"] and "Into-open" in ghost["text"], "holding a row lifts it with its icon and name: %s" % ghost)
    check("carried" in (row("Into-open").get_attribute("class") or ""), "the lifted row fades in the list")
    target = row("Books").bounding_box()
    page.mouse.move(target["x"] + 200, target["y"] + target["height"] / 2, steps=8)
    check("to Books" in page.locator(".drop-hint").inner_text(), "the hint names the folder under the pointer")
    page.keyboard.press("Escape")
    page.mouse.up()
    page.wait_for_timeout(300)
    check(page.locator(".drag-ghost").count() == 0 and page.locator(".drop-hint").count() == 0, "Escape puts the lifted row back")
    check("/documents" in page.url and row("Into-open").count() == 1, "Escape moves nothing")
    # with a finger: a hold lifts, moving before the hold scrolls instead
    def touch(name, to, hold):
        return page.evaluate("""async ([name, to, hold]) => {
            const find = (n) => [...document.querySelectorAll('tbody tr')].find(r => r.innerText.includes(n));
            const from = find(name).querySelector('.name-cell span').getBoundingClientRect();
            const at = {clientX: from.left + 5, clientY: from.top + from.height / 2};
            const ev = (type, where, el) => (el || window).dispatchEvent(new PointerEvent(type, {bubbles: true, cancelable: true,
                pointerId: 7, pointerType: 'touch', isPrimary: true, button: 0, buttons: 1, ...where}));
            ev('pointerdown', at, find(name).querySelector('.name-cell span'));
            if (!hold) ev('pointermove', {clientX: at.clientX, clientY: at.clientY + 30});
            await new Promise((r) => setTimeout(r, 500));
            const lifted = !!document.querySelector('.drag-ghost');
            const dest = find(to).getBoundingClientRect();
            const there = {clientX: dest.left + 200, clientY: dest.top + dest.height / 2};
            ev('pointermove', there);
            ev('pointerup', there);
            return lifted;
        }""", [name, to, hold])
    check(touch("Into-open", "Books", False) is False, "moving a finger before the hold scrolls, nothing lifts")
    check(row("Into-open").count() == 1, "a scroll moves nothing")
    check(touch("Into-open", "Books", True) is True, "holding a finger on a row lifts it")
    page.wait_for_function("() => ![...document.querySelectorAll('tr')].some(r => r.innerText.includes('Into-open'))", timeout=15000)
    check(True, "a row held and dropped with a finger moves into the folder")
    # holding a lifted row over a folder opens it, and the row can be dropped on the breadcrumb from there
    row("Books").get_by_role("link").click()
    page.wait_for_selector("tr:has-text('Into-open')", timeout=15000)
    box = row("Into-open").locator(".name-cell span").bounding_box()
    page.mouse.move(box["x"] + 5, box["y"] + box["height"] / 2)
    page.mouse.down()
    crumb = page.locator(".crumbs").get_by_role("link", name="My files").bounding_box()
    page.mouse.move(crumb["x"] + crumb["width"] / 2, crumb["y"] + crumb["height"] / 2, steps=8)
    page.mouse.up()
    page.wait_for_function("() => ![...document.querySelectorAll('tr')].some(r => r.innerText.includes('Into-open'))", timeout=15000)
    check(True, "a row pressed and moved with a mouse lifts at once and drops on the breadcrumb")
    page.locator(".crumbs").get_by_role("link", name="My files").click()
    page.wait_for_selector("tr:has-text('Into-open')", timeout=15000)
    check(row("Books").get_by_role("link").count() == 1 and "/documents" in page.url, "a short press is still a click: the list is shown")
    box = row("Into-open").locator(".name-cell span").bounding_box()
    page.mouse.move(box["x"] + 5, box["y"] + box["height"] / 2)
    page.mouse.down()
    target = row("Books").bounding_box()
    page.mouse.move(target["x"] + 200, target["y"] + target["height"] / 2, steps=8)
    page.wait_for_timeout(1300)
    opened = page.url
    page.keyboard.press("Escape")
    page.mouse.up()
    check(opened.rstrip("/").split("/")[-1] != "documents", "holding a lifted row over a folder opens it: %s" % opened)
    page.locator(".crumbs").get_by_role("link", name="My files").click()
    page.wait_for_selector("tr:has-text('Into-open')", timeout=15000)
    check(page.evaluate("() => document.querySelector('tbody tr a.name-cell').draggable") is False, "the link inside a row is not dragged by the browser")
    check(page.evaluate("() => getComputedStyle(document.querySelector('tbody tr')).userSelect") == "none", "rows are moved, their text is not selected")
    row("renamed in the browser").locator("input[type=checkbox]").check()
    page.locator(".selection").get_by_role("button", name="Archive").click()
    shot("confirm")
    page.locator("dialog").get_by_role("button", name="Archive").click()
    page.wait_for_function("() => ![...document.querySelectorAll('tr')].some(r => r.innerText.includes('renamed in the browser'))", timeout=15000)
    check(True, "archive removes it from the list")
    page.locator(".doc-tabs").get_by_role("link", name="Archive").click()
    page.wait_for_selector("tr:has-text('renamed in the browser')", timeout=15000)
    shot("archive")
    page.get_by_role("button", name="Restore").click()
    page.wait_for_selector("text=Nothing is archived", timeout=15000)
    check(True, "archive page lists it and restores it")
    page.goto(base + "/documents")
    page.wait_for_selector("tr:has-text('renamed in the browser')", timeout=15000)
    check(True, "the restored document is back in the list")

    # a change made elsewhere shows up without reloading the page
    page.evaluate("""async () => {
        const fd = new FormData();
        fd.append('parent', 'root');
        fd.append('file', new File(['%PDF-1.4 live'], 'pushed-live.pdf', {type: 'application/pdf'}));
        await fetch('/ui/api/documents/upload', {method: 'POST', body: fd});
    }""")
    page.wait_for_selector("tr:has-text('pushed-live')", timeout=15000)
    check(True, "the list updates live when something changes on the server")

    # delete forever from the trash, one item and then all that is left
    row_action("pushed-live", "Move to trash")
    row_action("Into-open", "Move to trash")
    page.goto(base + "/trash")
    row_action("pushed-live", "Delete forever")
    page.locator("dialog").get_by_role("button", name="Delete forever").click()
    page.wait_for_function("() => ![...document.querySelectorAll('tr')].some(r => r.innerText.includes('pushed-live'))", timeout=15000)
    check(page.locator("tr", has_text="Into-open").count() == 1, "Delete forever removes one item from the trash")
    # a folder in the trash with a folder in it: emptying the trash takes both, nothing stays behind
    shelf = page.request.post(base + "/ui/api/folders", data={"name": "Old shelf", "parentId": "trash"}).json()
    page.request.post(base + "/ui/api/folders", data={"name": "Inner shelf", "parentId": shelf["ID"]})
    page.reload()
    page.wait_for_selector("tr:has-text('Old shelf')", timeout=15000)
    page.get_by_role("button", name="Empty trash").click()
    page.locator("dialog").get_by_role("button", name="Empty trash").click()
    page.wait_for_selector("text=The trash is empty", timeout=15000)
    check(page.get_by_role("button", name="Empty trash").is_disabled(), "Empty trash deletes everything in it")
    listing = json.dumps(page.request.get(base + "/ui/api/documents").json())
    check("Inner shelf" not in listing and "Old shelf" not in listing, "a folder in the trash goes with what is in it")

    page.goto(base + "/activity")
    page.wait_for_selector("text=Archived \"renamed in the browser\"", timeout=15000)
    check(True, "activity page shows the history")
    shot("activity")
    page.get_by_role("tab", name="Sent emails").click()
    page.wait_for_selector("text=Not sent: email is not set up on this server", timeout=15000)
    check(True, "sent emails show an email refused without email set up, with the reason")

    import re
    # the other ways to connect are tucked away: the Devices page asks for no code and shows no code or command
    codes = []
    page.on("request", lambda r: codes.append(r.url) if r.url.endswith("/newcode") else None)
    page.goto(base + "/devices")
    page.get_by_role("button", name="Other ways to connect").wait_for(timeout=15000)
    page.wait_for_timeout(500)
    check(codes == [] and page.locator("output").count() == 0 and page.get_by_label("Commands to add a tablet").count() == 0, "the Devices page shows no code or command, and asks for no code: %s" % codes)
    page.get_by_role("button", name="Other ways to connect").click()
    page.wait_for_url("**/devices/other-ways", timeout=15000)
    check(codes == [] and page.locator("output").count() == 0 and page.locator(".way-row[aria-expanded=true]").count() == 0, "both ways are closed at first, and no code is made")
    page.get_by_role("button", name="Pair with a code").click()
    page.wait_for_function("() => /^[a-z]{8}$/.test(document.querySelector('output')?.innerText || '')", timeout=15000)
    check(len(codes) == 1, "opening Pair with a code makes a code: %s" % codes)
    shown = page.inner_text("output")
    page.context.grant_permissions(["clipboard-read", "clipboard-write"])
    page.locator(".way.open").get_by_role("button", name="Copy").click()
    page.wait_for_timeout(300)
    check(page.evaluate("navigator.clipboard.readText()") == shown, "Copy puts the code on the clipboard")
    page.get_by_role("button", name="Set up from a computer").click()
    check(page.locator(".way-row[aria-expanded=true]").count() == 1 and page.locator("output").count() == 0, "one way is open at a time")
    page.wait_for_function("() => /\\s[a-z]{8}\"\\s*$/.test(document.querySelector('[aria-label=\"Commands to add a tablet\"]')?.innerText || '')", timeout=15000)
    page.get_by_text(re.compile("sha256 before it runs it: [0-9a-f]{64}")).wait_for(timeout=15000)
    setup = page.get_by_label("Commands to add a tablet").inner_text()
    order = page.evaluate("() => { const f = document.querySelector('.way.open input'), c = document.querySelector('[aria-label=\"Commands to add a tablet\"]'); return !!f && !!(f.compareDocumentPosition(c) & Node.DOCUMENT_POSITION_FOLLOWING); }")
    check(order, "the tablet's address comes before the commands that use it")
    page.locator(".way.open").get_by_role("button", name="Copy").first.click()
    page.wait_for_timeout(300)
    copied = page.evaluate("navigator.clipboard.readText()")
    check(copied.replace("\r\n", "\n").strip() == setup.strip(), "Copy puts the commands on the clipboard: %r" % copied)
    check("homecloud-setup.sh" in setup and re.search(r' [a-z]{8}"$', setup.rstrip()), "Add a tablet shows the commands with the pairing code: %s" % setup)
    check(page.get_by_role("link", name="homecloud-setup.sh").get_attribute("href") == "/tablet/setup.sh", "Set up from a computer downloads the setup script")
    check(page.get_by_label("Command to repair after an update").inner_text().strip().endswith("--repair"), "Repair after update is one command")
    served = page.request.get(base + "/tablet/setup.sh")
    check(served.ok and served.text().startswith("#!/bin/sh") and "#==> pairing-3.29.qmd" in served.text(), "the setup script is served with its patches")
    check("echo '%s  /home/root/homecloud-setup.sh' | sha256sum -c && sh " % hashlib.sha256(served.body()).hexdigest() in setup,
          "the reMarkable checks the served script's sha256 before it runs it: %s" % setup)
    page.goto(base + "/devices")
    page.locator("button.device-row").first.wait_for(timeout=15000)
    check(True, "devices page lists the paired client")
    first_row = page.locator("button.device-row").first
    check(first_row.locator(".ig-dot").count() == 1 and first_row.locator("svg").count() == 1, "each device is one row: its dot, its name and a chevron")
    check(page.get_by_role("button", name="Unpair").count() == 0 and page.get_by_role("button", name="Link").count() == 0, "the list itself has no actions")
    check(page.locator("[title]").count() == 0, "no browser tooltips on Devices: the web ui shows its own")
    first_row.locator(".ig-dot").hover()
    page.locator("[role=tooltip].tip").wait_for(timeout=3000)
    check(page.locator("[role=tooltip].tip").inner_text().startswith("Status: "), "the device dot's tooltip says how it is")
    page.mouse.move(0, 0)
    check(page.locator("button.device-row", has_text="desktop").locator(".ig-dot.on").count() == 1, "a device that synced just now is green")
    shot("devices")
    page.locator("button.device-row", has_text="desktop").click()
    page.wait_for_url("**/tablet/*", timeout=15000)
    # the head names the tablet once its list is read
    page.locator(".tablet-head .tablet-name", has_text="desktop").wait_for(timeout=15000)
    check(page.locator(".tablet-tabs a.on").inner_text() == "Overview", "a tablet's page has its name over its tabs")
    check(page.get_by_role("link", name="Devices").count() >= 1 and page.locator(".crumbs", has_text="desktop").count() == 1, "a device opens its own page, under Devices")
    firsts = [t.strip() for t in page.locator(".ob-row .ob-row-text strong").all_inner_texts()[:2]]
    check(firsts[0].startswith("desktop") and firsts[1] == "Tablet link" and page.get_by_text("Paired", exact=True).count() == 0, "the device page opens with a header line and its link state: %s" % firsts)
    check(page.locator(".tablet-page .state-row").first.locator(".mark.good").inner_text().strip() == "Active", "a device that synced just now says Active in its header, in green")
    page.locator("button.ob-nav", has_text="Manage").click()
    page.get_by_role("button", name="Unpair", exact=True).wait_for(timeout=5000)
    check(page.locator(".ob-row-pair .ob-row-text").count() == 2 and page.get_by_role("button", name="Rename", exact=True).count() == 1, "Manage opens to the name, Model and Device id side by side, and Unpair: %d %d" % (page.locator(".ob-row-pair .ob-row-text").count(), page.get_by_role("button", name="Rename", exact=True).count()))
    check([t.split("\n")[0] for t in page.locator("button.ob-nav").all_inner_texts()] == [] and page.locator(".crumbs", has_text="Manage").count() == 1, "an unlinked tablet's Manage is a page of its own")
    # Unpair: an unlinked tablet shows it at its next sync; a failure stays on the row, a success takes the row away
    manage = page.url
    gone = manage.split("/tablet/")[1].split("/")[0]
    unpair_row = page.locator(".state-row", has_text="Unpair")
    check("On the tablet it will show as disconnected at its next sync." in unpair_row.inner_text(), "an unlinked tablet's Unpair says the tablet shows it at its next sync")
    page.route("**/ui/api/devices/*", lambda r: r.fulfill(status=500, content_type="application/json", body='{"error": "the disk is full"}') if r.request.method == "DELETE" else r.fallback())
    unpair_row.get_by_role("button", name="Unpair").click()
    page.locator("dialog[open]").get_by_role("button", name="Unpair").click()
    unpair_row.get_by_role("alert").wait_for(timeout=5000)
    check("Could not unpair: the disk is full" in unpair_row.get_by_role("alert").inner_text() and unpair_row.get_by_role("button", name="Unpair").is_enabled(), "a failed Unpair says why on its row, and can be pressed again")
    page.unroute("**/ui/api/devices/*")
    # the device as the server lists it once unpaired: gone, and the tablet's next sync can not bring it back
    # read straight from the server: a response the page fetched can lose its body to the next reload
    kept = json.dumps([d for d in page.request.get(base + "/ui/api/devices").json() if d["id"] != gone])
    page.route("**/ui/api/devices/*", lambda r: r.fulfill(status=200, content_type="application/json", body='{"tablet": "next-sync"}') if r.request.method == "DELETE" else r.fallback())
    page.route("**/ui/api/devices", lambda r: r.fulfill(status=200, content_type="application/json", body=kept))
    unpair_row.get_by_role("button", name="Unpair").click()
    page.locator("dialog[open]").get_by_role("button", name="Unpair").click()
    page.wait_for_url("**/devices", timeout=10000)
    page.get_by_text("Unpaired desktop").first.wait_for(timeout=5000)
    check(page.locator("button.device-row", has_text="desktop").count() == 0, "an unpaired device's row leaves the list")
    page.unroute("**/ui/api/devices/*")
    page.unroute("**/ui/api/devices")
    page.goto(manage)
    page.get_by_role("button", name="Unpair", exact=True).wait_for(timeout=10000)
    page.get_by_role("button", name="Back").click()
    check([t.split("\n")[0] for t in page.locator(".tablet-page button.ob-nav").all_inner_texts()] == ["Manage"], "an unlinked tablet has Manage only")
    check(page.get_by_role("button", name="Link", exact=True).count() == 1 and "unlink" not in page.locator("button.ob-nav", has_text="Manage").inner_text() and page.get_by_role("button", name="Fetch templates").count() == 0, "an unlinked tablet offers Link only")
    shot("device")
    # a tablet unlinked keeps its backups here: listed to download or delete, put back only once it is linked again
    page.route("**/ui/api/tablets/*/backups", lambda r: r.fulfill(status=200, content_type="application/json",
               body=json.dumps({"backups": [{"name": "20261217T180000Z.tar", "size": 104857600}], "job": None})))
    page.reload()
    kept_row = page.locator(".ob-row", has_text="Link the tablet to put one back.")
    kept_row.wait_for(timeout=15000)
    check(kept_row.get_by_role("button", name="Back up now").count() == 0 and kept_row.get_by_role("button", name="Load a backup").count() == 0,
          "an unlinked tablet's backups are listed, with nothing that needs the link")
    kept_row.get_by_role("button", name="Open").click()
    sheet = page.locator("dialog[open]")
    check(sheet.get_by_role("link", name="Download").count() == 1 and sheet.get_by_role("button", name="Delete").count() == 1 and sheet.get_by_role("button", name="Put back").count() == 0,
          "they can be downloaded or deleted, not put back")
    sheet.get_by_role("button", name="Close").click()
    page.unroute("**/ui/api/tablets/*/backups")
    page.reload()
    page.get_by_role("button", name="Link").wait_for(timeout=15000)
    # the tablet link, for an admin: three ways; over the home network or USB the form is the address, the password and
    # Link, nothing else. An address outside the private networks is refused before anything is sent, and an address
    # where nothing answers says so
    page.get_by_role("button", name="Link", exact=True).click()
    dialog = page.locator("dialog")
    ways = [t.split("\n")[0].strip() for t in dialog.locator(".link-ways button").all_inner_texts()]
    check(ways == ["Home network", "Tailscale", "USB"] and "command" not in dialog.inner_text().lower(),
          "the link offers three ways side by side, and no command: %s" % ways)
    tops = dialog.locator(".link-ways button").evaluate_all("(b) => b.map((e) => Math.round(e.getBoundingClientRect().top))")
    check(len(set(tops)) == 1, "the three ways stand side by side: %s" % tops)
    dialog.get_by_role("button", name="USB").click()
    check(dialog.get_by_label("Tablet address").input_value() == "10.11.99.1", "USB fills in the tablet's address over the cable")
    dialog.get_by_role("button", name="Back").click()
    dialog.get_by_role("button", name="Home network").click()
    form = [l.split("\n")[0].strip() for l in dialog.locator("label.field").all_inner_texts()]
    check(form == ["Tablet address", "Root password"] and dialog.locator("input[type=checkbox], details, .notice").count() == 0
          and dialog.locator(".field small").all_inner_texts() == ["On the tablet: Settings, Help, About, Copyrights and licenses."],
          "the home network form is the address, the password with where to find it, and Link: %s" % form)
    check(dialog.get_by_role("button", name="Link", exact=True).is_disabled(), "Link waits for the address and the password")
    dialog.locator("input[type=password]").fill("CHANGE_ME")
    dialog.get_by_label("Tablet address").fill("198.51.100.1")
    dialog.get_by_role("button", name="Link", exact=True).click()
    dialog.get_by_role("alert").wait_for(timeout=15000)
    check("not on a private network" in dialog.get_by_role("alert").inner_text(), "the link refuses an address outside the private networks")
    def refused(address, said, within=15000):
        dialog.get_by_label("Tablet address").fill(address)
        dialog.locator("input[type=password]").fill("CHANGE_ME")
        dialog.get_by_role("button", name="Link", exact=True).click()
        page.wait_for_function("(s) => new RegExp(s).test(document.querySelector('dialog [role=alert]')?.innerText || '')", arg=said, timeout=within)
    refused("127.0.0.1:2222", "port is 22")
    check(True, "the form tries the tablet's SSH port only")
    refused("127.0.0.1", "this server's own address")
    check(True, "the server's own address is refused before anything is sent")
    # a failed lookup, a closed port, silence and another SSH server get one answer, after one wait
    refused("nothing.invalid", "No reMarkable answered", 20000)
    check("Tailscale or USB" in dialog.get_by_role("alert").inner_text() and "command" not in dialog.get_by_role("alert").inner_text(),
          "the link says no tablet answered, and what to do next")
    check(dialog.locator("button.primary").count() == 1, "the link dialog has one primary action")
    dialog.get_by_role("button", name="Cancel").click()
    # the tablet answered: its key is pinned and shown in one line, with an optional check folded; the password goes
    # with the key that answered, and a wrong one keeps the form
    def answered(usb):
        body = {"device": "x", "address": "10.11.99.1" if usb else "192.0.2.10", "password": usb, "linked": False, "fingerprint": "SHA256:CHANGE_ME" if usb else "", "plan": [], "home": "unknown"}
        probes = []
        page.route("**/probe", lambda route: (probes.append(1), route.fulfill(status=200, content_type="application/json", body=json.dumps(body))))
        page.get_by_role("button", name="Link", exact=True).click()
        dialog.get_by_role("button", name="Home network").click()
        dialog.get_by_label("Tablet address").fill(body["address"])
        dialog.locator("input[type=password]").fill("CHANGE_ME")
        return probes
    answered(False)
    sent = []
    page.route("**/link", lambda route: (sent.append(route.request.post_data_json), route.fulfill(status=400, content_type="application/json", body=json.dumps({"error": "Wrong password. Try again.", "reach": "error"}))))
    dialog.get_by_role("button", name="Link", exact=True).click()
    dialog.get_by_role("alert").wait_for(timeout=5000)
    check(sent == [] and "not on your home network" in dialog.get_by_role("alert").inner_text() and "Tailscale" in dialog.get_by_role("alert").inner_text()
          and dialog.locator("input[type=password]").count() == 1, "off the home network no password is sent, and the form says what to do instead")
    dialog.get_by_role("button", name="Cancel").click()
    page.unroute("**/probe")
    probes = answered(True)
    dialog.get_by_role("button", name="Link", exact=True).click()
    dialog.get_by_role("alert").wait_for(timeout=5000)
    check(len(sent) == 1 and sent[0].get("confirmed") == "SHA256:CHANGE_ME" and sent[0].get("password") == "CHANGE_ME",
          "Link reads the key, then sends the password with the key that answered")
    check(dialog.get_by_role("alert").inner_text().strip() == "Wrong password. Try again." and dialog.get_by_label("Tablet address").count() == 1
          and dialog.locator("input[type=password]").input_value() == "" and "RM_HOME_NETWORKS" not in dialog.inner_text(),
          "a wrong password says so in the form, which stays, and a server that cannot tell the home network links anyway, silently")
    check(dialog.get_by_label("The tablet's key").inner_text().strip() == "SHA256:CHANGE_ME" and dialog.locator(".link-key").inner_text().startswith("Tablet key")
          and dialog.locator("details.link-compare").get_attribute("open") is None, "the tablet's key shows in one line, its check folded")
    dialog.get_by_text("Check it (optional)").click()
    compare = dialog.locator("details.link-compare").inner_text()
    check("ssh-keyscan 10.11.99.1 > tablet-keys.txt" in compare and "ssh-keygen -lf tablet-keys.txt" in compare,
          "Check it gives the two commands for the owner's own computer over USB")
    dialog.locator("input[type=password]").fill("CHANGE_ME")
    dialog.get_by_role("button", name="Link", exact=True).click()
    for _ in range(50):
        if len(sent) == 2:
            break
        page.wait_for_timeout(100)
    check(len(sent) == 2 and len(probes) == 1, "a second try sends the password again without reading the key again: %d %d" % (len(sent), len(probes)))
    page.unroute("**/link")
    dialog.get_by_role("button", name="Cancel").click()
    page.unroute("**/probe")
    # Tailscale: no password; an approval its rules ask for is shown as a link to open, not followed
    approval = {"error": "Tailscale wants you to approve this once", "approve": "https://login.tailscale.com/a/CHANGE_ME", "reach": "error"}
    page.route("**/tailscale", lambda route: route.fulfill(status=400, content_type="application/json", body=json.dumps(approval)))
    page.get_by_role("button", name="Link").click()
    dialog.get_by_role("button", name="Tailscale").click()
    dialog.get_by_label("Tailscale name or address").fill("remarkable")
    dialog.get_by_role("button", name="Link", exact=True).click()
    dialog.get_by_role("alert").wait_for(timeout=5000)
    shown = dialog.get_by_role("alert").locator("a")
    check(dialog.locator("input[type=password]").count() == 0 and shown.get_attribute("href") == approval["approve"] and shown.get_attribute("target") == "_blank"
          and "approve this once" in dialog.get_by_role("alert").inner_text(), "Tailscale asks for no password and shows its approval as a link")
    dialog.get_by_role("button", name="Cancel").click()
    page.unroute("**/tailscale")
    links = page.evaluate("async () => (await (await fetch('/ui/api/tablets')).json()).links")
    check(links == [], "no tablet is linked: %s" % links)
    device = page.evaluate("async () => (await (await fetch('/ui/api/devices')).json())[0].id")
    plan = page.evaluate("async (d) => (await fetch('/ui/api/tablets/' + d + '/actions/fetch-templates')).json()", device)
    check([s["kind"] for s in plan["steps"]] == ["read", "keep"], "Fetch templates says it reads the tablet and writes nothing there: %s" % plan)
    fonts = page.evaluate("async (d) => (await fetch('/ui/api/tablets/' + d + '/actions/fetch-fonts')).json()", device)
    check([s["kind"] for s in fonts["steps"]] == ["read", "keep"] and fonts["steps"][0]["path"] == "/usr/bin/xochitl", "Fetch fonts reads the interface and writes nothing on the tablet: %s" % fonts)
    ran = page.evaluate("async (d) => (await fetch('/ui/api/tablets/' + d + '/actions/fetch-templates', {method: 'POST'})).status", device)
    check(ran == 404, "an action needs a linked tablet: %s" % ran)
    patches = page.evaluate("async (d) => (await fetch('/ui/api/tablets/' + d + '/actions/install-patches')).json()", device)
    check([s["path"] for s in patches["steps"]] == ["/home/root/xovi/exthome/qt-resource-rebuilder/homecloud-3.29.qmd", "/home/root/xovi/exthome/qt-resource-rebuilder/pairing-3.29.qmd", "/home/root/.config/homecloud/config.qml"] and all(s["kind"] == "write" for s in patches["steps"]), "Install patches writes the two patches and their config.qml under /home/root only: %s" % patches)
    restart = page.evaluate("async (d) => (await fetch('/ui/api/tablets/' + d + '/actions/restart')).json()", device)
    check([s["kind"] for s in restart["steps"]] == ["restart"], "a restart of the interface is its own action: %s" % restart)
    ran = page.evaluate("async (d) => (await fetch('/ui/api/tablets/' + d + '/actions/restart', {method: 'POST'})).status", device)
    check(ran == 404, "a restart needs a linked tablet: %s" % ran)
    pair = page.evaluate("async (d) => (await fetch('/ui/api/tablets/' + d + '/actions/pair')).json()", device)
    writes = [s["path"] for s in pair["steps"] if s["kind"] == "write"]
    system = ("/etc/hosts", "/etc/systemd/system/rmfakecloud-proxy.service", "/usr/local/share/ca-certificates/ca.crt", "/etc/ssl/certs/ca-certificates.crt")
    check("/home/root/rmfakecloud/install.sh" in writes and all(p.startswith("/home/root/") or p in system for p in writes), "Pair writes the patches, a code, the proxy's installer and the proxy's own system files only: %s" % writes)
    check(any(s["kind"] == "run" for s in pair["steps"]) and pair["steps"][-1]["kind"] == "restart", "Pair says it runs the proxy's installer and restarts the interface: %s" % pair)
    tripletap = page.evaluate("async (d) => (await fetch('/ui/api/tablets/' + d + '/actions/install-tripletap')).json()", device)
    tapped = [s["path"] for s in tripletap["steps"] if s["kind"] == "write"]
    check(all(p.startswith("/home/root/xovi-tripletap/") or p in ("/etc/systemd/system/xovi-tripletap.service", "/etc/systemd/system/multi-user.target.wants/xovi-tripletap.service") for p in tapped) and tripletap["steps"][-1]["kind"] == "restart", "Install triple-tap writes its own files and its service only: %s" % tapped)
    reapply = page.evaluate("async (d) => (await fetch('/ui/api/tablets/' + d + '/actions/reapply')).json()", device)
    check(reapply["steps"][0]["kind"] == "run" and all(s.get("path", "/etc/hosts") in system for s in reapply["steps"]), "Re-apply is the cloud proxy alone: %s" % reapply)
    # one action at a time: while one runs, every button of the link waits, not only the one pressed
    mine = {"device": device, "reach": "ok", "linked": True, "unpaired": False, "current": True, "version": "3.29.1.0", "product": "reMarkable Paper Pro Move", "tripletap": "", "obsidian": "", "paprika": "", "pairing": None, "pairExpired": False}
    held_action = []
    page.route("**/ui/api/tablets", lambda r: r.fulfill(status=200, content_type="application/json", body=json.dumps({"links": [mine]})))
    page.route("**/actions/reapply", lambda r: held_action.append(r) if r.request.method == "POST" else r.continue_())
    # the tablet's page reads the tablet as it opens, quietly: what changed on the tablet shows without Check link
    reads = []
    # the tablet's slots, read by the OS folder: none here until the OS step says what they are
    page.route("**/ui/api/tablets/*/os", lambda r: r.fulfill(status=200, content_type="application/json", body="{}"))
    page.route("**/ui/api/tablets/*/check*", lambda r: (reads.append(1), r.fulfill(status=200, content_type="application/json", body=json.dumps(mine))))
    # an update waits: a quiet dot on the tablet's row in the list, and the link's row on its page says it in one line
    mine.update({"current": False, "updates": 2, "pieces": {"dispatcher": {"state": "update", "installed": "15", "pinned": "16"}, "patches": {"state": "changed", "pinned": "66f8b58b"}, "tripletap": {"state": "none", "pinned": "v1.1.1"}}})
    page.goto(base + "/devices")
    page.locator("button.device-row .update-dot").first.wait_for(timeout=15000)
    check(page.locator("button.device-row .update-dot").count() == 1 and page.locator(".update-dot").first.get_attribute("aria-label") == "2 updates available", "the tablet's row in Devices has one quiet dot for its updates")
    page.goto(base + "/devices/" + device)
    page.get_by_text("15 to 16.").wait_for(timeout=15000)
    page.wait_for_timeout(500)
    check(len(reads) == 1 and page.locator("[role=status], .toast").filter(has_text="The link works").count() == 0, "opening the tablet's page reads the tablet once, with no toast: %d" % len(reads))
    # the page: a header line, then one row per folder, each with the state of its worst row and a page of its own
    marks = lambda row: page.locator(".ob-row", has=page.locator("strong").filter(has_text=re.compile("^%s$" % re.escape(row)))).locator(".mark").all_inner_texts()
    head = lambda: page.locator(".tablet-page .state-row").first.locator(".mark").all_inner_texts()
    SLUG = {"Cloud": "cloud", "Interface": "interface", "Software": "software", "Tools": "tools", "Backups": "backups", "Manage": "manage"}
    def folder(name):
        page.goto(base + "/tablet/" + device + "/" + SLUG[name])
        page.locator(".tablet-section").wait_for(timeout=15000)
        return page.locator(".tablet-section")
    def front():
        page.goto(base + "/tablet/" + device)
        page.locator("button.ob-nav").first.wait_for(timeout=15000)
    summary = lambda: [" ".join(t.split()) for t in page.locator(".tablet-page button.ob-nav").all_inner_texts()]
    check(summary() == ["Cloud Sync, patches, repairs Patches: changed", "Interface The reMarkable UI and its mods", "Software Updates and your way back 3.29.1.0", "Tools Settings, files", "Manage Rename, unlink, unpair"],
          "each folder is one row that says its worst row in a few words: %s" % summary())
    check(page.locator("button.ob-nav", has_text="Interface").locator(".mark.bad").count() == 0 and page.locator("button.ob-nav", has_text="Cloud").locator(".mark.warn").count() == 1, "a folder's dot is its worst row's colour; an optional piece not installed is none")
    columns = page.evaluate("() => [...new Set([...document.querySelectorAll('.tablet-page button.ob-nav .state-st')].map((e) => Math.round(e.getBoundingClientRect().left)))]")
    check(len(columns) == 1, "every folder's state starts in one column: %s" % columns)
    shot("tablet-closed")
    page.locator("button.ob-nav", has_text="Cloud").click()
    page.wait_for_url("**/cloud", timeout=15000)
    check(marks("Patches") == ["Changed"] and page.locator(".crumbs", has_text="Cloud").count() == 1 and page.get_by_role("button", name="Back").count() == 1, "a folder opens as a page of its own, under the tablet, with Back")
    page.reload()
    page.locator(".tablet-section").wait_for(timeout=15000)
    check(marks("Patches") == ["Changed"], "a folder's page has its own address: a reload stays on it")
    page.get_by_role("button", name="Back").click()
    page.get_by_text("15 to 16.").wait_for(timeout=15000)
    check(page.locator(".ob-row", has_text="Link software").get_by_role("button", name="Update").count() == 1, "an older dispatcher is an update of the link's software, with one Update button")
    cloud = folder("Cloud")
    check(marks("Patches") == ["Changed"] and cloud.get_by_role("button", name="Reinstall", exact=True).count() == 0 and cloud.get_by_role("button", name="Install", exact=True).count() == 0, "while the link is older, the pieces show their state only")
    iface = folder("Interface")
    # the optional pieces open in place, under Interface: no link to the package manager, and while the link is
    # older they show their state only
    iface.get_by_role("heading", name="Extras").wait_for(timeout=15000)
    check(iface.get_by_role("link", name="Choose").count() == 0 and iface.locator("a[href*='/mods']").count() == 0 and iface.locator(".mark.bad").count() == 0,
          "Extras is a list on the tablet's page, not a way to the mods, and a piece not installed is no fault")
    mine.update({"current": True, "updates": 0, "pieces": {"dispatcher": {"state": "current", "installed": "16", "pinned": "16"}, "patches": {"state": "current", "installed": "66f8b58b", "pinned": "66f8b58b"}, "tripletap": {"state": "current", "installed": "v1.1.1", "pinned": "v1.1.1"}, "proxy": {"state": "current", "installed": "v0.0.11", "pinned": "v0.0.11"}}})
    cloud = folder("Cloud")
    page.get_by_text("Version 66f8b58b.").wait_for(timeout=15000)
    patchrow = cloud.locator(".ob-row", has=page.locator("strong").filter(has_text=re.compile("^Patches$")))
    check([b.strip() for b in patchrow.get_by_role("button").all_inner_texts()] == ["Reinstall patches"] and marks("Patches") == ["Installed"] and patchrow.locator(".mark.good").count() == 1, "installed at the pinned version: Installed in green, with a quiet Reinstall patches")
    check("Reinstall reapplies the Home cloud patches only." in patchrow.inner_text(), "Reinstall patches says in one line that it covers the Home cloud patches only")
    check(cloud.locator(".ob-row", has_text="Cloud proxy").locator("button.quiet", has_text="Reconnect").count() == 1, "the cloud proxy keeps a quiet Reconnect for after a software update")
    check(cloud.get_by_role("heading", name="Cloud connection").count() == 1 and cloud.locator(".ob-row", has_text="Sync").get_by_role("button", name="Sync now").count() == 1, "Cloud has Sync with Sync now, then the cloud connection")
    # Sync now: the server tells the tablet to sync; an asleep one is said so
    synced = []
    page.route("**/ui/api/devices/*/sync", lambda r: (synced.append(r.request.method), r.fulfill(status=409, content_type="application/json", body=json.dumps({"error": "The tablet is not connected now. It syncs as it wakes."}))))
    cloud.get_by_role("button", name="Sync now").click()
    page.get_by_text("It syncs as it wakes").wait_for(timeout=10000)
    check(synced == ["POST"], "Sync now asks the server once and says when the tablet is asleep: %s" % synced)
    page.unroute("**/ui/api/devices/*/sync")
    # Reinstall patches: asked first, then the patches are written again
    patch_calls = []
    page.route("**/actions/install-patches*", lambda r: (patch_calls.append((r.request.method, r.request.url)), r.fulfill(status=200, content_type="application/json", body=json.dumps({"steps": [{"kind": "write", "path": "/home/root/a"}]} if r.request.method == "GET" else {}))))
    patchrow.get_by_role("button", name="Reinstall patches").click()
    asked = page.locator("dialog[open]").inner_text()
    page.locator("dialog[open]").get_by_role("button", name="Cancel").click()
    check("Reinstall the patches?" in asked and not any(m == "POST" for m, u in patch_calls), "Reinstall patches asks first, and runs nothing when declined")
    page.unroute("**/actions/install-patches*")
    # the owner's Rust tools in their place: installed at their own version, with no Re-apply, Update or Install that
    # would put the Go proxy or the shell triple-tap over them
    original = dict(mine["pieces"])
    mine["pieces"].update({"proxy": {"state": "current", "installed": "1.0.0", "pinned": "1.0.0", "tool": "rmfakecloud-proxy-rs"},
                           "tripletap": {"state": "current", "installed": "1.0.0", "pinned": "1.0.0", "tool": "xovi-tripletap-rs", "repair": True}})
    proxyrow = folder("Cloud").locator(".ob-row", has_text="Cloud proxy")
    page.get_by_text("By rmfakecloud-proxy-rs.").wait_for(timeout=15000)
    check(proxyrow.get_by_role("button").count() == 0 and "Version 1.0.0." in proxyrow.text_content(), "the Rust proxy shows its own version and no button that would replace it")
    taprow = folder("Interface").locator(".state-row", has=page.locator("strong").filter(has_text=re.compile("^Triple-tap$")))
    page.get_by_text("run xovi-tripletap repair on the tablet").wait_for(timeout=15000)
    check(taprow.get_by_role("button").count() == 0 and marks("Triple-tap") == ["Installed"],
          "the Rust triple-tap has its own row in Extras, with no button that would replace it, and says when it wants its repair")
    mine["pieces"] = original
    # each piece's config.qml, checked against the token the server keeps: Repair is on that piece's own row, offered
    # only when its token is refused; Cloud keeps the cloud connection alone
    mine["configs"] = {"homecloud": {"state": "ok"}, "rmobsidian": {"state": "ok"}, "rmpaprika": {"state": "refused"}}
    mine["pieces"].update({"obsidian": {"state": "current", "installed": "1a2b3c4d", "pinned": "1a2b3c4d"}, "paprika": {"state": "current", "installed": "0.4.0", "pinned": "0.4.0"}})
    cloud = folder("Cloud")
    page.get_by_text("Version 66f8b58b.").wait_for(timeout=15000)
    groups = [h.strip() for h in cloud.locator("h2").all_inner_texts()]
    check(groups == ["Cloud connection"] and marks("Patches") == ["Connected"] and cloud.locator(".ob-row", has_text="rMPaprika app").count() == 0, "Cloud holds the cloud connection only: %s" % groups)
    iface = folder("Interface")
    page.get_by_text("The tablet's token no longer works.").wait_for(timeout=15000)
    vault = iface.locator(".state-row", has=page.locator("strong").filter(has_text=re.compile("^Send to vault$")))
    paprika = iface.locator(".state-row", has=page.locator("strong").filter(has_text=re.compile("^rMPaprika app$")))
    check(marks("rMPaprika app") == ["Token refused"] and marks("Send to vault") == ["Connected"] and vault.get_by_role("button").count() == 0,
          "a working token says Connected with no button, a refused one Token refused: %s %s" % (marks("Send to vault"), marks("rMPaprika app")))
    repaired = []
    page.route("**/actions/repair-config*", lambda r: (repaired.append(r.request.url), r.fulfill(status=200, content_type="application/json", body='{"client": "rmpaprika", "restarted": true, "mods": true}')))
    paprika.get_by_role("button", name="Repair").click()
    page.get_by_text("rMPaprika app repaired").wait_for(timeout=10000)
    check(len(repaired) == 1 and repaired[0].endswith("client=rmpaprika"), "Repair of a refused token is one click on that piece's row and names its client: %s" % repaired)
    shot("tablet-pieces")
    page.unroute("**/actions/repair-config*")
    mine.pop("configs")
    # Install, Remove and Update all, each on the tablet's page: Update all only for installed pieces with an update,
    # one confirmation naming them and their versions, one restart, and never a piece that is not installed
    mine["pieces"].update({"obsidian": {"state": "update", "installed": "1a2b3c4d", "pinned": "5e6f7a8b"}, "paprika": {"state": "none", "installed": "", "pinned": "0.4.0"},
                           "converter": {"state": "update", "installed": "07b208e5", "pinned": "99aa88bb"}})
    mine["system"] = {"os": "3.29.1.0", "webui": "false", "converter": "active"}
    iface = folder("Interface")
    page.get_by_text("Needs the USB web interface on").wait_for(timeout=15000)
    paprika = iface.locator(".state-row", has=page.locator("strong").filter(has_text=re.compile("^rMPaprika app$")))
    convert = iface.locator(".state-row", has=page.locator("strong").filter(has_text=re.compile("^Convert$")))
    check(marks("rMPaprika app") == ["Not installed"] and paprika.locator(".mark.bad").count() == 0 and paprika.get_by_role("button", name="Install").count() == 1,
          "a piece not installed says so without a fault, with Install on its row")
    check(convert.get_by_role("button", name="Remove").count() == 1 and convert.get_by_role("button", name="Update").count() == 1, "Convert has its Update and its Remove on its row")
    pieces_ran = []
    page.route("**/actions/install-*", lambda r: (pieces_ran.append(r.request.url.rsplit("/", 1)[1]), r.fulfill(status=200, content_type="application/json", body="{}")))
    iface.locator(".state-row", has=page.locator("strong").filter(has_text=re.compile("^Update all$"))).get_by_role("button", name="Update all").click()
    asked = page.locator("dialog[open]").inner_text()
    page.locator("dialog[open]").get_by_role("button", name="Update all and restart").click()
    page.get_by_text("Updated Send to vault, Convert").wait_for(timeout=15000)
    check("Send to vault 1a2b3c4d to 5e6f7a8b" in asked and "Convert 07b208e5 to 99aa88bb" in asked and "restarts once" in asked and "rMPaprika" not in asked,
          "Update all names each installed piece with an update and its versions, and none that is not installed: %s" % asked)
    check(pieces_ran == ["install-obsidian?later=true", "install-converter"], "one run: each piece but the last written without a restart, the last one restarts once: %s" % pieces_ran)
    page.unroute("**/actions/install-*")
    for k in ("obsidian", "paprika", "converter"):
        del mine["pieces"][k]
    del mine["system"]
    folder("Software")
    check(marks("Software") == ["Tested"], "software the patches were checked on says Tested: %s" % marks("Software"))
    # a software update since: not tested, and templates fetched before may have changed
    mine.update({"version": "3.30.0.1", "fits": False, "tested": False, "patchesFor": "3.29", "templatesStale": True, "fontsStale": False})
    mine["pieces"]["patches"] = {"state": "none", "installed": "", "pinned": "66f8b58b"}
    mine["tries"] = {"patches": {"version": "3.30.0.1", "worked": False}}
    cloud = folder("Cloud")
    page.get_by_text("The interface patches are tested on 3.29.").wait_for(timeout=15000)
    check(cloud.get_by_role("button", name="Reconnect").count() == 1, "on software not tested only the interface patches wait for Install anyway; the rest runs")
    patches = page.locator(".ob-row", has=page.locator("strong").filter(has_text=re.compile("^Patches$")))
    check(patches.get_by_role("button").count() == 0, "while Install anyway is off, the patches wait on software they were not tested on, with no button")
    # Install anyway, once the server offers it
    mine["anyway"] = True
    folder("Cloud")
    page.get_by_text("The interface patches are tested on 3.29.").wait_for(timeout=15000)
    check(patches.get_by_text("Did not work on 3.30.0.1: put back.").count() == 1, "a trial that was put back is remembered in the row")
    patches.get_by_role("button", name="Install anyway").click()
    dialog = page.locator("dialog[open]")
    dialog.get_by_text("The entry may not appear, or the interface may not start").wait_for(timeout=5000)
    shot("anyway")
    dialog.get_by_role("button", name="Cancel").click()
    mine["tries"] = {"patches": {"version": "3.30.0.1", "worked": True}}
    mine["pieces"]["patches"] = {"state": "current", "installed": "66f8b58b", "pinned": "66f8b58b"}
    page.reload()
    page.get_by_text("Worked on this tablet on 3.30.0.1.").wait_for(timeout=15000)
    mine.update({"version": "3.29.1.0", "fits": True, "tested": True, "anyway": False, "templatesStale": False, "templatesFetched": True})
    mine.pop("tries")
    # the tablet's system, read by Check link, shown read only but for its buttons
    mine["system"] = {"os": "3.29.1.0", "active": "/dev/mmcblk0p3", "next": "/dev/mmcblk0p3", "pending": "0", "autoupdate": "on", "engine": "active", "mods": "yes", "xovi": "yes", "xoviversion": "0.3.3-r3", "qrr": "yes", "qrrversion": "19.0.1-r1", "appload": "no", "hashtab": "yes", "vellum": "yes", "vellumversion": "0.3.3-r0", "vellumos": "3.29.1.0", "hashtabos": "3.29.1.0"}
    front()
    names = [t.split("\n")[0].strip() for t in page.locator(".tablet-page button.ob-nav").all_inner_texts()]
    check(names == ["Cloud", "Interface", "Software", "Tools", "Manage"], "the tablet's page is a header and five folders; fonts and templates are under Users and server: %s" % names)
    check(head() == ["Linked"] and page.get_by_role("button", name="Check link").count() == 0 and page.get_by_role("button", name="Read the tablet now").count() == 1, "the link is a state, Linked, with a small button to read the tablet now")
    shot("tablet")
    interface = folder("Interface")
    check(marks("reMarkable UI") == ["Running"] and marks("Mods") == ["Running"] and "xovi 0.3.3" in interface.inner_text() and marks("Hash table") == ["Matches"] and "Built for 3.29.1.0." in interface.inner_text() and "qt-resource-rebuilder 19.0.1." in interface.inner_text(), "Interface says the interface and the mods run and the hash table matches the tablet's software")
    check(interface.locator(".ob-row", has_text="AppLoad").count() == 0, "a row for what the tablet does not have is hidden")
    columns = page.evaluate("() => [...new Set([...document.querySelectorAll('.tablet-section .state-st')].map((e) => Math.round(e.getBoundingClientRect().left)))]")
    check(len(columns) == 1, "on a folder's page, every row's state starts in one column: %s" % columns)
    # Restart, for the interface and for the mods: asked first, since every start counts against the tablet's limit
    restarts = []
    page.route("**/actions/restart", lambda r: (restarts.append(r.request.method), r.fulfill(status=200, content_type="application/json", body='{"mods": true}')))
    interface.locator(".ob-row", has_text="reMarkable UI").get_by_role("button", name="Restart").click()
    asked = page.locator("dialog[open]").inner_text()
    page.locator("dialog[open]").get_by_role("button", name="Cancel").click()
    check("Restart the reMarkable UI?" in asked and restarts == [], "Restart asks first, and does nothing when declined")
    interface.locator(".ob-row", has=page.locator("strong").filter(has_text=re.compile("^Mods$"))).get_by_role("button", name="Restart").click()
    page.locator("dialog[open]").get_by_role("button", name="Restart").click()
    page.get_by_text("The interface restarts").wait_for(timeout=10000)
    check(restarts == ["POST"], "confirmed, the mods' Restart runs the link's restart once: %s" % restarts)
    page.unroute("**/actions/restart")
    # Stop the mods, Rebuild the hash table and the sleep screen: each asked first; a tool's output shows in a dialog
    acted = []
    def answer_act(r):
        acted.append((r.request.method, r.request.url.split("/tablets/")[1]))
        body = {"code": 0, "output": "[qtrb] hashtab saved", "mods": True} if "rebuild-hashtable" in r.request.url else {"running": True, "set": True, "mods": True}
        r.fulfill(status=200, content_type="application/json", body=json.dumps(body))
    page.route("**/actions/stock-start", answer_act)
    page.route("**/actions/rebuild-hashtable", answer_act)
    page.route("**/actions/sleep-screen-reset", answer_act)
    page.route("**/sleep-screen", answer_act)
    modsrow = interface.locator(".ob-row", has=page.locator("strong").filter(has_text=re.compile("^Mods$")))
    modsrow.get_by_role("button", name="Stop").click()
    asked = page.locator("dialog[open]").inner_text()
    page.locator("dialog[open]").get_by_role("button", name="Stop the mods").click()
    page.get_by_text("The interface runs without the mods").wait_for(timeout=10000)
    check("until its next restart" in asked and acted[-1] == ("POST", device + "/actions/stock-start"), "Stop asks first, then starts the interface without the mods: %s" % acted)
    interface.locator(".ob-row", has_text="Hash table").get_by_role("button", name="Rebuild").click()
    asked = page.locator("dialog[open]").inner_text()
    page.locator("dialog[open]").get_by_role("button", name="Rebuild and restart").click()
    page.locator("dialog[open]").get_by_label("Output").wait_for(timeout=10000)
    check("passcode" in asked and "[qtrb] hashtab saved" in page.locator("dialog[open]").inner_text(), "Rebuild says the tablet asks for its passcode, then shows what the tool printed")
    page.locator("dialog[open]").get_by_role("button", name="Close").click()
    png = b"\x89PNG\r\n\x1a\n" + b"made up picture"
    interface.get_by_label("Sleep screen picture").set_input_files(files=[{"name": "sleep.png", "mimeType": "image/png", "buffer": png}])
    asked = page.locator("dialog[open]").inner_text()
    page.locator("dialog[open]").get_by_role("button", name="Set and restart").click()
    page.get_by_text("Sleep screen set").wait_for(timeout=10000)
    check("sleep.png" in asked and acted[-1] == ("PUT", device + "/sleep-screen"), "Choose sends the PNG once confirmed: %s" % acted)
    n = len(acted)
    interface.locator(".ob-row", has_text="Sleep screen").get_by_role("button", name="Reset").click()
    page.locator("dialog[open]").get_by_role("button", name="Cancel").click()
    check(len(acted) == n, "Reset asks first, and does nothing when declined")
    for r in ["**/actions/stock-start", "**/actions/rebuild-hashtable", "**/actions/sleep-screen-reset", "**/sleep-screen"]:
        page.unroute(r)
    shot("tablet-interface")
    # Tools, Keep awake: off unless the server says so; on, it waits for the first poke and says what it costs;
    # on but not reaching the tablet, its line says why and the switch can still turn it off
    mine["keepAwake"] = {"on": False, "awake": False, "at": 0, "pen": "", "error": ""}
    tools = folder("Tools")
    awake_row = tools.locator(".ob-row", has=page.locator("strong").filter(has_text=re.compile("^Keep awake$")))
    awake_switch = awake_row.get_by_role("switch", name="Keep awake")
    check(not awake_switch.is_checked() and "The tablet does not go to sleep. Uses more battery. No sleep screen, so no passcode prompt." in awake_row.inner_text(), "Keep awake is off, with what it does and what it costs")
    sets, polls = [], []
    page.route("**/keep-awake", lambda r: (sets.append(r.request.post_data), r.fulfill(status=200, content_type="application/json", body=json.dumps({"on": json.loads(r.request.post_data)["on"], "awake": False, "at": 0, "pen": "", "error": ""}))) if r.request.method == "PUT"
               else (polls.append(1), r.fulfill(status=200, content_type="application/json", body=json.dumps({"on": True, "awake": True, "at": 1, "pen": "event2", "error": ""}))))
    awake_switch.click()
    page.wait_for_function("() => [...document.querySelectorAll('[role=switch]')].some((s) => s.getAttribute('aria-label') === 'Keep awake' && s.checked && !s.disabled)", timeout=10000)
    check(sets == ['{"on":true}'] and len(polls) >= 1 and awake_switch.is_checked(), "on: one request, then read back until the tablet is awake: %s %s" % (sets, polls))
    awake_switch.click()
    page.wait_for_function("() => [...document.querySelectorAll('[role=switch]')].some((s) => s.getAttribute('aria-label') === 'Keep awake' && !s.checked && !s.disabled)", timeout=10000)
    check(sets[-1] == '{"on":false}', "off is one request, with nothing read after it: %s" % sets)
    page.unroute("**/keep-awake")
    mine["keepAwake"] = {"on": True, "awake": False, "at": 0, "pen": "", "error": "The tablet is not reachable: wake it, then try again."}
    page.get_by_text("Not awake now: The tablet is not reachable").wait_for(timeout=20000)
    check(awake_switch.is_checked() and awake_switch.is_enabled(), "on but not awake: the line says why, and the switch can turn it off")
    # a running Paprika timer holds the tablet awake apart from the switch: a line says until when, and goes with it
    held = int(time.time()) + 600
    mine["keepAwake"] = {"on": False, "awake": True, "at": 1, "pen": "event2", "error": "", "heldUntil": held}
    timer_row = tools.locator(".state-row", has_text="Paprika timer")
    timer_row.wait_for(timeout=20000)
    check("Kept awake by a Paprika timer until " in timer_row.inner_text() and not awake_switch.is_checked(), "a Paprika timer's hold has its own line, and the switch stays off")
    mine["keepAwake"] = {"on": False, "awake": False, "at": 0, "pen": "", "error": "", "heldUntil": 0}
    timer_row.wait_for(state="detached", timeout=20000)
    del mine["keepAwake"]
    # Manage, Unpair of a linked tablet: its confirmation says the tablet is told and its interface restarts once
    unpairs = []
    page.route("**/ui/api/devices/*", lambda r: (unpairs.append(r.request.url), r.fulfill(status=500, body="{}")) if r.request.method == "DELETE" else r.fallback())
    folder("Manage").locator(".state-row", has_text="Unpair").get_by_role("button", name="Unpair").click()
    asked = page.locator("dialog[open]").inner_text()
    page.locator("dialog[open]").get_by_role("button", name="Cancel").click()
    check("The tablet is told now" in asked and "Its interface restarts once." in asked and unpairs == [], "a linked tablet's Unpair says its interface restarts once, and Cancel unpairs nothing: %s" % asked)
    page.unroute("**/ui/api/devices/*")
    # Tools: the system partition mods' Re-enable, xovi's Debug, and Uninstall Vellum, whose button names what goes
    tools = folder("Tools")
    check(all(tools.locator(".ob-row", has_text=n).count() == 1 for n in ["System partition mods", "xovi-extensions", "Vellum"]), "Tools has Re-enable, Debug and Uninstall where the tablet has Vellum and xovi")
    removed = []
    page.route("**/actions/vellum-uninstall*", lambda r: (removed.append(r.request.url.split("/actions/")[1]), r.fulfill(status=200, content_type="application/json", body=json.dumps({"code": 0, "output": "removed"}))))
    tools.locator(".ob-row", has=page.locator("strong").filter(has_text=re.compile("^Vellum$"))).get_by_role("button", name="Uninstall").click()
    sheet = page.locator("dialog[open]")
    check(sheet.get_by_role("button", name="Remove Vellum", exact=True).count() == 1, "the mods stay unless chosen")
    sheet.get_by_role("radio", name=re.compile("Remove the mods too")).click()
    check(sheet.get_by_role("button", name="Remove Vellum and its mods").count() == 1, "with the mods, the button says they go too")
    sheet.get_by_role("button", name="Cancel").click()
    check(removed == [], "Cancel removes nothing")
    tools.locator(".ob-row", has=page.locator("strong").filter(has_text=re.compile("^Vellum$"))).get_by_role("button", name="Uninstall").click()
    page.locator("dialog[open]").get_by_role("radio", name=re.compile("Remove the mods too")).click()
    page.locator("dialog[open]").get_by_role("button", name="Remove Vellum and its mods").click()
    page.locator("dialog[open]").get_by_label("Output").wait_for(timeout=10000)
    check(removed == ["vellum-uninstall-all?confirmed=vellum-uninstall-all"], "confirmed, the request names the action again: %s" % removed)
    page.locator("dialog[open]").get_by_role("button", name="Close").click()
    page.unroute("**/actions/vellum-uninstall*")
    shot("tablet-tools")
    osgroup = folder("Software")
    switch = osgroup.get_by_role("switch", name="Automatic updates")
    check(marks("Update") == ["None waiting"] and switch.is_checked(), "Software shows the update state and automatic updates as a switch, on")
    # Turn off: only on this press, once confirmed with what it changes; the request names the action again. The
    # switch moves at once and holds until a read says the same; a failure puts it back and says why
    asked_updates = []
    held_updates = []
    page.route("**/actions/updates-*", lambda r: (asked_updates.append(r.request.url), held_updates.append(r)))
    switch.click()
    confirm_text = page.locator("dialog[open]").inner_text()
    page.locator("dialog[open]").get_by_role("button", name="Cancel").click()
    check(asked_updates == [] and "interface restarts" in confirm_text and "copy" in confirm_text and switch.is_checked(), "Turn off asks first, saying the interface restarts and a copy is kept; declined, the switch stays")
    switch.click()
    page.locator("dialog[open]").get_by_role("button", name="Turn off and restart").click()
    page.wait_for_timeout(300)
    check(len(asked_updates) == 1 and not switch.is_checked() and asked_updates[0].endswith("/actions/updates-off?confirmed=updates-off"), "confirmed, the switch is off at once while the tablet works: %s" % asked_updates)
    shot("tablet-os")
    mine["system"].update({"autoupdate": "off", "engine": "inactive"})
    held_updates[0].fulfill(status=200, content_type="application/json", body=json.dumps({"autoupdate": "off", "engine": "inactive", "backup": "/home/root/.homecloud/backup/xochitl.conf.x", "restarted": True, "mods": True}))
    page.get_by_text("Automatic updates are off").wait_for(timeout=15000)
    page.wait_for_timeout(500)
    check(not switch.is_checked(), "the tablet's answer keeps it off")
    held_updates.clear()
    switch.click()
    page.locator("dialog[open]").get_by_role("button", name="Turn on and restart").click()
    page.wait_for_timeout(300)
    check(switch.is_checked(), "turned on, it moves at once too")
    held_updates[0].fulfill(status=502, content_type="application/json", body=json.dumps({"error": "the tablet is not reachable"}))
    page.get_by_text("Automatic updates stay off").wait_for(timeout=15000)
    check(not switch.is_checked(), "a failure puts the switch back and says why")
    page.unroute("**/actions/updates-*")
    mine["system"].update({"autoupdate": "on", "engine": "active"})
    # Tools, Settings: one setting at a time, secrets hidden, each change asked first; or put back from a copy
    conf_calls = []
    conf_read = {"sections": [{"name": "General", "settings": [{"key": "WebInterfaceEnabled", "value": "false"}, {"key": "SleepTimeout", "value": "1200"}, {"key": "DeveloperPassword", "hidden": True}]}],
                 "copies": ["xochitl.conf.20261217T170202Z.1762", "xochitl.conf.20261217T165439Z.92184"]}
    def answer_conf(r):
        conf_calls.append((r.request.method, r.request.url, r.request.post_data))
        body = conf_read if r.request.method == "GET" else {"backup": "xochitl.conf.x", "restarted": True, "mods": True}
        r.fulfill(status=200, content_type="application/json", body=json.dumps(body))
    page.route("**/ui/api/tablets/*/config**", answer_conf)
    tools = folder("Tools")
    toolrow = lambda name: tools.locator(".ob-row", has=page.locator("strong").filter(has_text=re.compile("^%s$" % name)))
    toolrow("Settings").get_by_role("button", name="Open").click()
    sheet = page.locator("dialog[open]")
    sheet.get_by_label("Find a setting").wait_for(timeout=15000)
    general = sheet.get_by_label("General", exact=True)
    check(general.get_by_text("Hidden").count() == 1 and general.locator("li", has_text="DeveloperPassword").get_by_role("button").count() == 0 and general.get_by_role("switch", name="WebInterfaceEnabled").count() == 1,
          "Settings lists each section with its values; a secret says Hidden and has no control; on or off is a switch")
    shot("tablet-settings")
    sheet.get_by_label("Find a setting").fill("language")
    check(sheet.get_by_text("No setting matches.").count() == 1, "the search narrows the list")
    sheet.get_by_label("Find a setting").fill("")
    general.get_by_role("switch", name="WebInterfaceEnabled").click()
    confirm_text = page.locator("dialog[open]").last.inner_text()
    page.locator("dialog[open]").last.get_by_role("button", name="Set and restart").click()
    page.get_by_text("WebInterfaceEnabled set").wait_for(timeout=15000)
    puts = [c for c in conf_calls if c[0] == "PUT"]
    check("Restarts" in confirm_text and "copy" in confirm_text and len(puts) == 1 and json.loads(puts[0][2]) == {"section": "General", "key": "WebInterfaceEnabled", "value": "true"},
          "a switch asks first, saying the interface restarts and a copy is kept, then sends that one setting: %s" % puts)
    general.locator("li", has_text="SleepTimeout").get_by_role("button", name="Change").click()
    check(sheet.get_by_label("Value", exact=True).input_value() == "1200" and sheet.get_by_role("button", name="Set", exact=True).is_disabled(), "Change opens the value in place; Set waits for a change")
    sheet.get_by_label("Value", exact=True).fill("600")
    sheet.get_by_role("button", name="Set", exact=True).click()
    page.locator("dialog[open]").last.get_by_role("button", name="Set and restart").click()
    page.get_by_text("SleepTimeout set").wait_for(timeout=15000)
    puts = [c for c in conf_calls if c[0] == "PUT"]
    check(len(puts) == 2 and json.loads(puts[1][2]) == {"section": "General", "key": "SleepTimeout", "value": "600"}, "a value is set the same way: %s" % puts[1:])
    check(sheet.get_by_role("combobox").count() == 0 and sheet.locator("button.ob-nav", has_text="Earlier settings").count() == 1 and "2 kept" in sheet.locator("button.ob-nav", has_text="Earlier settings").inner_text(),
          "Earlier settings is a folder row that says how many copies are kept, no drop-down")
    sheet.locator("button.ob-nav", has_text="Earlier settings").click()
    copies_list = sheet.get_by_label("Earlier settings", exact=True)
    copies_list.wait_for(timeout=5000)
    check(copies_list.locator("li").count() == 2 and copies_list.get_by_role("button", name="Put back").count() == 2, "it opens to the dated copies, each with its own Put back")
    copies_list.locator("li").nth(1).get_by_role("button", name="Put back").click()
    confirm_text = page.locator("dialog[open]").last.inner_text()
    page.locator("dialog[open]").last.get_by_role("button", name="Put back and restart").click()
    page.get_by_text("Settings put back").wait_for(timeout=15000)
    posts = [c for c in conf_calls if c[0] == "POST"]
    check("Replaces all" in confirm_text and len(posts) == 1 and json.loads(posts[0][2]) == {"copy": "xochitl.conf.20261217T165439Z.92184"},
          "Put back asks first and puts back the copy of that row: %s" % posts)
    sheet.get_by_role("button", name="Back", exact=True).click()
    sheet.get_by_label("Find a setting").wait_for(timeout=5000)
    sheet.get_by_role("button", name="Close").click()
    page.unroute("**/ui/api/tablets/*/config**")
    # Backups: made on a press and followed as it runs; put back only once confirmed, named again in the request
    backups = {"backups": [], "job": None}
    backup_calls = []
    def answer_backups(r):
        backup_calls.append((r.request.method, r.request.url))
        if r.request.method == "POST" and r.request.url.endswith("/backups"):
            backups["job"] = {"kind": "backup", "done": 0, "total": 0, "started": "2026-12-17T18:00:00Z", "ended": "", "error": "",
                              "step": 1, "steps": 3, "stepName": "Reaching the tablet", "cancellable": True, "files": 0}
        elif r.request.method == "POST" and r.request.url.endswith("/backups/cancel"):
            backups["job"] = dict(backups["job"], ended="failed", error="cancelled", cancellable=False)
        elif r.request.method == "POST" and "/backups/upload?" in r.request.url:
            backups["backups"] = [{"name": "20261217T180000Z.tar", "size": 104857600}, {"name": "20261201T000000Z.tar", "size": 1048576}]
        elif r.request.method == "POST":
            restores = sum(1 for m, u in backup_calls if m == "POST" and u.endswith("/restore?confirmed=restore"))
            backups["job"] = {"kind": "restore", "done": 52428800, "total": 104857600, "started": "2026-12-17T18:1%d:00Z" % restores, "ended": "", "error": "",
                              "step": 3, "steps": 4, "stepName": "Sending the backup", "cancellable": True}
        elif r.request.method == "DELETE":
            backups["backups"] = []
        r.fulfill(status=200, content_type="application/json", body=json.dumps(backups))
    page.route("**/ui/api/tablets/*/backups**", answer_backups)
    # what a put back replaced, listed from the tablet and taken back only once confirmed
    replaced_calls = []
    swap_pending = [True]
    def answer_replaced(r):
        replaced_calls.append((r.request.method, r.request.url))
        if r.request.url.endswith("/replaced/finish"):
            swap_pending[0] = False
            body = {"finished": True}
        elif r.request.method == "GET":
            body = {"replaced": [{"name": "20261217T170000Z.42", "documents": 3, "size": 2097152}], "pending": swap_pending[0]}
        else:
            body = {"complete": True, "mods": "yes", "replaced": "20261217T190000Z.43"}
        r.fulfill(status=200, content_type="application/json", body=json.dumps(body))
    page.route("**/ui/api/tablets/*/replaced**", answer_replaced)
    page.reload()
    check(page.locator(".tablet-tabs a").all_inner_texts() == ["Overview", "Mods", "Backups", "Software", "Tools"], "a linked tablet has five tabs: %s" % page.locator(".tablet-tabs a").all_inner_texts())
    tools = folder("Backups")
    check(page.locator(".tablet-tabs a.on").inner_text() == "Backups", "backups have a tab of their own")
    toolrow("Backups").get_by_text("Documents and settings, kept on this server.").wait_for(timeout=15000)
    check(toolrow("Backups").get_by_role("button", name="Open").count() == 0, "with no backup kept, Backups has only Back up now")
    toolrow("Backups").get_by_role("button", name="Back up now").click()
    # held at its first step, with nothing counted yet: the step in words and a bar that moves without a figure
    toolrow("Backups").get_by_text("Backing up: Reaching the tablet (step 1 of 3)").wait_for(timeout=15000)
    check(toolrow("Backups").get_by_role("progressbar").get_attribute("value") is None, "before anything is counted the bar moves without a figure")
    backups["job"] = dict(backups["job"], done=52428800, total=104857600, step=2, stepName="Receiving the documents")
    toolrow("Backups").get_by_text("Backing up: Receiving the documents, 50 MB of about 100 MB (step 2 of 3)").wait_for(timeout=15000)
    bar = toolrow("Backups").get_by_role("progressbar")
    check(toolrow("Backups").get_by_role("button", name="Back up now").is_disabled() and abs(float(bar.get_attribute("value")) - 0.5) < 0.01,
          "a running backup names its step and shows how far it is on a bar, and Back up now waits")
    # its status line and bar take the row's width under the name, with Cancel and the other buttons on the row below
    job_line = toolrow("Backups").get_by_role("status").bounding_box()
    job_row = toolrow("Backups").bounding_box()
    job_cancel = toolrow("Backups").get_by_role("button", name="Cancel").bounding_box()
    job_bar = bar.bounding_box()
    check(job_line["width"] > job_row["width"] * 0.8 and job_bar["width"] > job_row["width"] * 0.8 and job_cancel["y"] > job_bar["y"] + job_bar["height"] and job_line["height"] < 40,
          "a running backup's status and bar are full-width lines, its buttons under them: %s %s %s %s" % (job_row, job_line, job_bar, job_cancel))
    backups.update({"backups": [{"name": "20261217T180000Z.tar", "size": 104857600}], "job": dict(backups["job"], done=104857600, step=3, files=120, ended="20261217T180000Z.tar")})
    page.get_by_text("Backup kept").wait_for(timeout=15000)
    # how it ended stays on the row, read after read and after a reload, until it is dismissed
    backed_line = toolrow("Backups").get_by_role("status")
    page.wait_for_timeout(2500)
    check(re.fullmatch(r"Backed up .+, 120 files, 100 MB, checked\.", backed_line.inner_text()) is not None, "a kept backup is said on the row: %r" % backed_line.inner_text())
    # a put back cut off (a battery gone flat) is said on the row, with a button that finishes it
    page.reload()
    toolrow("Backups").get_by_text("A put back was cut off before it finished.").wait_for(timeout=15000)
    check(toolrow("Backups").get_by_role("status").inner_text().startswith("Backed up "), "the kept line is still there after a reload")
    toolrow("Backups").get_by_role("button", name="Finish it").click()
    page.get_by_text("Put back finished").wait_for(timeout=15000)
    toolrow("Backups").get_by_role("button", name="Finish it").wait_for(state="detached", timeout=15000)
    # idle, the row has the same shape: the summary on one full-width line, the buttons on the row below
    kept_summary = toolrow("Backups").get_by_text(re.compile("^1 kept, the newest from "))
    kept_summary.wait_for(timeout=15000)
    kept_lines = kept_summary.evaluate("e => { const r = document.createRange(); r.selectNodeContents(e); return new Set([...r.getClientRects()].map((x) => Math.round(x.top))).size; }")
    kept_box = kept_summary.bounding_box()
    kept_open = toolrow("Backups").get_by_role("button", name="Open").bounding_box()
    toolrow("Backups").get_by_role("button", name="Dismiss").click()
    check(toolrow("Backups").get_by_role("status").count() == 0, "Dismiss takes the kept line away")
    kept_open = toolrow("Backups").get_by_role("button", name="Open").bounding_box()
    check(kept_lines == 1 and kept_open["y"] > kept_box["y"] + kept_box["height"],
          "an idle Backups row says its summary on one line, its buttons under it: %d lines, %s %s" % (kept_lines, kept_box, kept_open))
    check(any(m == "POST" and u.endswith("/replaced/finish") for m, u in replaced_calls), "a put back that was cut off is said, and finished on a press: %s" % replaced_calls)
    toolrow("Backups").get_by_role("button", name="Open").click()
    page.locator("dialog[open]").get_by_text("3 documents, 2 MB").wait_for(timeout=15000)
    page.locator("dialog[open]").get_by_role("button", name="Take back").click()
    take_text = page.locator("dialog[open]").last.inner_text()
    page.locator("dialog[open]").last.get_by_role("button", name="Take back and restart").click()
    page.get_by_text("Documents taken back").wait_for(timeout=15000)
    check("3 documents" in take_text and "can be taken back too" in take_text and any(m == "POST" and u.endswith("/replaced/20261217T170000Z.42/restore?confirmed=restore") for m, u in replaced_calls),
          "what a put back replaced is listed, and taken back only once confirmed: %s" % replaced_calls)
    page.locator("dialog[open]").get_by_role("button", name="Close").click()
    toolrow("Backups").get_by_role("button", name="Open").click()
    sheet = page.locator("dialog[open]")
    link = sheet.get_by_role("link", name="Download")
    check(link.get_attribute("href").endswith("/backups/20261217T180000Z.tar") and "100 MB" in sheet.inner_text(), "a kept backup is listed with its size and a download")
    link.click()
    confirm_text = page.locator("dialog[open]").last.inner_text()
    page.locator("dialog[open]").last.get_by_role("button", name="Cancel").click()
    check("cloud token" in confirm_text, "a backup download asks first, naming the cloud token it holds")
    sheet.get_by_role("button", name="Put back").click()
    confirm_text = page.locator("dialog[open]").last.inner_text()
    page.locator("dialog[open]").last.get_by_role("button", name="Cancel").click()
    check("Documents changed since this backup go back to how they were then" in confirm_text and "Documents made since stay" in confirm_text and not any(m == "POST" and "/restore" in u for m, u in backup_calls), "Put back asks first, naming what goes back and what stays")
    sheet.get_by_role("button", name="Put back").click()
    page.locator("dialog[open]").last.get_by_role("button", name="Put back and restart").click()
    page.wait_for_timeout(500)
    check(any(m == "POST" and u.endswith("/backups/20261217T180000Z.tar/restore?confirmed=restore") for m, u in backup_calls), "confirmed, the restore names itself again: %s" % backup_calls)
    page.locator("dialog[open]").get_by_role("button", name="Close").click()
    # a put back being sent names its step, shows the bytes sent on a bar, and can be cancelled until the tablet has it all
    toolrow("Backups").get_by_text("Putting back: Sending the backup, 50 MB of 100 MB (step 3 of 4)").wait_for(timeout=15000)
    check(abs(float(toolrow("Backups").get_by_role("progressbar").get_attribute("value")) - 0.625) < 0.01, "the bar counts the steps done and the bytes sent")
    toolrow("Backups").get_by_role("button", name="Cancel").click()
    toolrow("Backups").get_by_text("The put back did not finish: cancelled").wait_for(timeout=15000)
    check(any(m == "POST" and u.endswith("/backups/cancel") for m, u in backup_calls), "Cancel stops a put back still being sent: %s" % backup_calls)
    toolrow("Backups").get_by_role("button", name="Open").click()
    page.locator("dialog[open]").get_by_role("button", name="Put back").click()
    page.locator("dialog[open]").last.get_by_role("button", name="Put back and restart").click()
    page.locator("dialog[open]").get_by_role("button", name="Close").click()
    toolrow("Backups").get_by_text("Putting back: Sending the backup").wait_for(timeout=15000)
    # once the tablet has it all, it swaps the documents in to the end: no Cancel
    backups["job"] = dict(backups["job"], done=104857600, step=4, stepName="Swapping the documents in", cancellable=False)
    toolrow("Backups").get_by_text("Putting back: Swapping the documents in (step 4 of 4)").wait_for(timeout=15000)
    check(toolrow("Backups").get_by_role("button", name="Cancel").count() == 0, "a put back the tablet has whole is not cancelled")
    backups["job"] = dict(backups["job"], ended="restored")
    page.get_by_text("Backup put back").wait_for(timeout=15000)
    # the row reads the list again once a put back ends, before the stand-ins go
    page.wait_for_timeout(1000)
    # a backup downloaded before is loaded back, named by its file, and listed once the server checked it
    page.locator('input[type=file][aria-label="Backup file"]').set_input_files({"name": "tablet-20261201T000000Z.tar", "mimeType": "application/x-tar", "buffer": b"x" * 1024})
    page.get_by_text("Backup loaded").wait_for(timeout=15000)
    check(any(m == "POST" and u.endswith("/backups/upload?file=tablet-20261201T000000Z.tar") for m, u in backup_calls) and "2 kept" in toolrow("Backups").inner_text(),
          "Load a backup sends the file with its name and lists it: %s" % backup_calls)
    loaded_line = toolrow("Backups").get_by_role("status").inner_text()
    check(loaded_line.startswith("Loaded the backup from ") and loaded_line.endswith(", 1 MB, checked."), "a loaded backup is said on the row with its date, size and check: %r" % loaded_line)
    # a backup of the tablet before a reset (another host key): listed with a note, put back after a second question
    backups["backups"][1]["otherTablet"] = True
    page.reload()
    toolrow("Backups").get_by_role("button", name="Open").click()
    sheet = page.locator("dialog[open]")
    old = sheet.locator("li", has=page.locator('a[href$="/backups/20261201T000000Z.tar"]'))
    old.get_by_text("made before this tablet was reset or replaced").wait_for(timeout=15000)
    check(old.get_by_role("link", name="Download").count() == 1, "a backup from before a reset is listed with a note and a download")
    old.get_by_role("button", name="Put back").click()
    page.locator("dialog[open]").last.get_by_role("button", name="Put back and restart").click()
    second = page.locator("dialog[open]").last
    second.get_by_role("button", name="Put it back").wait_for(timeout=15000)
    check("reset or replaced" in second.inner_text(), "putting it back asks once more, naming the reset")
    second.get_by_role("button", name="Put it back").click()
    page.wait_for_timeout(500)
    check(any(m == "POST" and u.endswith("/backups/20261201T000000Z.tar/restore?confirmed=restore&tablet=other") for m, u in backup_calls),
          "confirmed twice, the put back names the other tablet: %s" % backup_calls)
    sheet.get_by_role("button", name="Close").click()
    page.unroute("**/ui/api/tablets/*/backups**")
    page.unroute("**/ui/api/tablets/*/replaced**")
    # Files: any folder listed, any file downloaded; changes only under /home/root, deletes asked first
    file_calls = []
    def answer_files(r):
        file_calls.append((r.request.method, r.request.url, r.request.post_data_buffer))
        path = urllib.parse.parse_qs(urllib.parse.urlparse(r.request.url).query).get("path", [""])[0]
        items = [{"name": "notes", "kind": "folder", "size": 4096, "modified": 0}, {"name": "a.txt", "kind": "file", "size": 2048, "modified": 0}, {"name": "id.key", "kind": "file", "size": 100, "modified": 0, "holds": "kept"}, {"name": "config.qml", "kind": "file", "size": 900, "modified": 0, "holds": "token"}] if path.startswith("/home") else [{"name": "home", "kind": "folder", "size": 4096, "modified": 0}]
        r.fulfill(status=200, content_type="application/json", body=json.dumps({"path": path, "items": items} if r.request.method == "GET" else {"size": 5}))
    page.route("**/ui/api/tablets/*/files**", answer_files)
    tools = folder("Tools")
    toolrow("Files").get_by_role("button", name="Open").click()
    sheet = page.locator("dialog[open]")
    sheet.get_by_text("a.txt").wait_for(timeout=15000)
    download = sheet.get_by_role("link", name="Download").first
    keyrow = sheet.locator("li", has=page.locator("strong", has_text="id.key"))
    check(keyrow.get_by_role("link", name="Download").count() == 0 and "Kept back" in keyrow.inner_text(), "a key file is kept back: no Download")
    sheet.locator("li", has=page.locator("strong", has_text="config.qml")).get_by_role("link", name="Download").click()
    token_text = page.locator("dialog[open]").last.inner_text()
    page.locator("dialog[open]").last.get_by_role("button", name="Cancel").click()
    check("cloud token" in token_text, "a file that holds a cloud token asks first, naming the risk")
    check("2 KB" in sheet.inner_text() and download.get_attribute("href").endswith("/files/download?path=%2Fhome%2Froot%2Fa.txt") and sheet.get_by_role("button", name="Upload").is_enabled(),
          "Files opens in /home/root, folders first, with a download for each file and Upload")
    sheet.locator("li", has=page.locator("strong", has_text="a.txt")).get_by_role("button", name="Delete").click()
    confirm_text = page.locator("dialog[open]").last.inner_text()
    page.locator("dialog[open]").last.get_by_role("button", name="Delete").click()
    page.get_by_text("a.txt deleted").wait_for(timeout=15000)
    check("cannot be undone" in confirm_text and any(m == "DELETE" and u.endswith("/files?path=%2Fhome%2Froot%2Fa.txt") for m, u, _ in file_calls), "Delete asks first, then deletes that file")
    sheet.get_by_label("File to upload").set_input_files({"name": "up.txt", "mimeType": "text/plain", "buffer": b"hello"})
    page.get_by_text("up.txt is on").wait_for(timeout=15000)
    check(any(m == "PUT" and u.endswith("/files?path=%2Fhome%2Froot%2Fup.txt") and b == b"hello" for m, u, b in file_calls), "an upload goes into the folder shown, as it is")
    # a name that is there already: asked first, and replaced only once confirmed
    sheet.get_by_label("File to upload").set_input_files({"name": "id.key", "mimeType": "text/plain", "buffer": b"new"})
    replace_text = page.locator("dialog[open]").last.inner_text()
    page.locator("dialog[open]").last.get_by_role("button", name="Cancel").click()
    page.wait_for_timeout(300)
    check("Replace id.key?" in replace_text and not any(m == "PUT" and "id.key" in u for m, u, _ in file_calls), "an upload over a file of that name asks first")
    sheet.get_by_label("File to upload").set_input_files({"name": "id.key", "mimeType": "text/plain", "buffer": b"new"})
    page.locator("dialog[open]").last.get_by_role("button", name="Replace").click()
    page.get_by_text("id.key is on").wait_for(timeout=15000)
    check(any(m == "PUT" and u.endswith("/files?path=%2Fhome%2Froot%2Fid.key&replace=yes") for m, u, _ in file_calls), "confirmed, the upload says it replaces")
    sheet.locator(".file-path").get_by_role("button", name="/").first.click()
    sheet.get_by_role("button", name="home/").wait_for(timeout=15000)
    check(sheet.get_by_role("button", name="Upload").is_disabled() and "Read only here" in sheet.inner_text() and sheet.get_by_role("button", name="Delete").count() == 0, "outside /home/root it is read only, and says so")
    sheet.get_by_role("button", name="Close").click()
    page.unroute("**/ui/api/tablets/*/files**")
    # OS, as reManager has it: the two slot cards, the other slot checked before it boots next, reMarkable's versions
    # with one Install press that names every step it runs, one progress bar with Cancel until the tablet has the
    # image, and Reboot as a press of its own; each change asks first, and the request names it again
    os_calls = []
    slots = {"os": "3.29.1.0", "running": 3, "next": 3, "other": 2, "pending": False, "install": "none", "job": None, "bootable": [3], "switch": "supported", "versions": {"3": "3.29.1.0"}}
    def answer_os(r):
        url = r.request.url
        os_calls.append((r.request.method, url))
        if "/os/check/" in url:
            body = {"slot": 2, "sound": True, "fsck": "ok", "version": "3.28.0.2"}
        elif "/os/switch/" in url:
            slots["next"] = 2
            body = {"next": 2}
        elif url.endswith("/os/images"):
            body = {"model": "chiappa", "host": "images.example.com", "images": [
                {"version": "3.30.0.1", "size": 524288000, "older": False, "confirm": None},
                {"version": "3.29.1.0", "size": 524288000, "older": False, "confirm": None},
                {"version": "3.29.0.9", "size": 524288000, "older": True, "confirm": "3.29.0.9 chiappa images.example.com"}]}
        elif url.endswith("/os/install"):
            os_calls.append(("BODY", r.request.post_data))
            slots["job"] = {"kind": "os-install", "done": 262144000, "total": 524288000, "ended": "", "error": "", "step": 1, "steps": 3, "step_name": "download", "cancellable": True}
            body = {"version": json.loads(r.request.post_data)["version"]}
        elif url.endswith("/os/install/cancel"):
            slots["job"] = dict(slots["job"], ended="cancelled", cancellable=False)
            body = {"cancelled": True}
        elif "/os/reboot" in url:
            body = {"restarting": True}
        elif "/os/image" in url:
            slots["install"] = "running"
            body = {"version": "3.30.0.1"}
        elif url.endswith("/os/done"):
            # as the server does: the slot the install wrote, with the version it holds, is remembered
            slots.update({"install": "none", "pending": True, "next": 2, "versions": {"2": "3.28.0.2", "3": "3.29.1.0"}})
            body = {"worked": True, "pending": True, "log": ["Software updated"]}
        else:
            body = slots
        r.fulfill(status=200, content_type="application/json", body=json.dumps(body))
    page.route("**/ui/api/tablets/*/os**", answer_os)
    # whether the installed mods fit a version, as Mods answers it: demo fits no 3.30
    def answer_fit(r):
        version = r.request.url.rsplit("/", 1)[1]
        state = "none" if version == "3.30.0.1" else "works"
        r.fulfill(status=200, content_type="application/json", body=json.dumps({"os": version, "now": "3.29.1.0", "rows": [{"name": "demo", "installed": "1.0", "state": state, "version": "", "why": ""}]}))
    page.route("**/ui/api/mods/tablets/*/check-os/*", answer_fit)
    # the rows show at once, saying the tablet is being read, while the first read waits
    held = []
    def answer_slow(r):
        if held is not None and r.request.url.endswith("/os"):
            held.append(r)
            return
        answer_os(r)
    page.unroute("**/ui/api/tablets/*/os**")
    page.route("**/ui/api/tablets/*/os**", answer_slow)
    page.reload()
    osgroup = folder("Software")
    osgroup.get_by_text("Reading the tablet…").wait_for(timeout=15000)
    waiting, held = held, None
    for r in waiting:
        answer_os(r)
    slotrow = lambda name: osgroup.locator(".ob-row", has=page.locator("strong").filter(has_text=re.compile("^%s$" % name)))
    card = lambda letter: slotrow("Slots").get_by_role("button", name=re.compile("^Slot %s:" % letter))
    card("B").wait_for(timeout=15000)
    check(card("B").get_attribute("aria-label") == "Slot B: 3.29.1.0, running, next boot" and card("B").is_disabled()
          and card("A").get_attribute("aria-label") == "Slot A: version not read, standby" and card("A").is_enabled(),
          "the cards name each slot's version and whether it runs, boots next or stands by; the one that boots next is not chosen")
    # the other slot is checked first, and a sound slot never seen running, nor installed here, is not booted
    card("A").click()
    page.get_by_text("it was not seen running here").wait_for(timeout=15000)
    check(any("/os/check/2" in u for m, u in os_calls) and not any("/os/switch/" in u for m, u in os_calls), "a slot not seen working is checked, then not switched to")
    # a model whose bootloader the link does not know: said so, and no card is chosen
    slots["switch"] = "unsupported"
    page.reload()
    slotrow("Slots").get_by_text("Switching slots is not supported on this model.").wait_for(timeout=15000)
    check(card("A").is_disabled(), "a model the link cannot check offers no switch, and says so")
    slots["switch"] = "supported"
    slots["bootable"] = [2, 3]
    page.reload()
    card("A").click()
    page.locator("dialog[open]").get_by_role("button", name="Switch boot slot").wait_for(timeout=15000)
    confirm_text = page.locator("dialog[open]").inner_text()
    page.locator("dialog[open]").get_by_role("button", name="Switch boot slot").click()
    page.get_by_text("Slot A boots at the next restart").wait_for(timeout=15000)
    check("starts 3.28.0.2 from slot A" in confirm_text and "Nothing restarts now" in confirm_text and any(u.endswith("/os/switch/2?confirmed=os-switch") for m, u in os_calls),
          "choosing slot A names its version, says nothing restarts, and is sent confirmed: %s" % os_calls)
    # while a restart waits: Reboot is offered, the versions are not, and choosing the running slot undoes the switch
    slotrow("Reboot to start slot A").wait_for(timeout=15000)
    check(slotrow("Software versions").count() == 0 and card("B").is_enabled() and card("A").is_disabled(), "a waiting restart hides the versions and offers going back")
    slots["next"] = 3
    page.reload()
    # reMarkable's versions, newest first, each with whether the installed mods fit it
    versions = osgroup.locator(".os-versions")
    versions.get_by_role("button", name=re.compile("^Install 3.29.0.9")).wait_for(timeout=15000)
    check("Install anyway 3.30.0.1 · Newest" in versions.inner_text() and "Mods that do not fit it: demo" in versions.inner_text()
          and "Install 3.29.1.0 · Runs now" in versions.inner_text() and "The installed mods fit it" in versions.inner_text()
          and "Mods fit" in card("B").inner_text(),
          "the list marks the newest, the one that runs now, and the mods that do not fit: %s" % versions.inner_text())
    # one press names every step it runs, and the mods that do not fit; Cancel sends nothing
    versions.get_by_role("button", name=re.compile("^Install anyway 3.30.0.1")).click()
    first = page.locator("dialog[open]").last.inner_text()
    check(page.locator("dialog[open]").last.get_by_role("button", name="Install anyway").count() == 1, "a version the mods do not fit is installed anyway, by that name")
    page.locator("dialog[open]").last.get_by_role("button", name="Cancel").click()
    page.wait_for_timeout(300)
    check(all(w in first for w in ["One press runs these steps", "downloads 3.30.0.1 (500 MB) from images.example.com", "reMarkable's checksum", "writes slot A", "Cancel works during steps 1 to 3", "Nothing switches or restarts by itself", "Not every installed mod fits 3.30.0.1: demo"])
          and not any(m == "BODY" for m, u in os_calls), "the confirmation names every step and sends nothing when cancelled: %s" % first)
    # an older version is confirmed again, by the server's words
    versions.get_by_role("button", name=re.compile("^Install 3.29.0.9")).click()
    page.locator("dialog[open]").last.get_by_role("button", name="Install", exact=True).click()
    second = page.locator("dialog[open]").last.inner_text()
    page.locator("dialog[open]").last.get_by_role("button", name="Install the older version").click()
    page.wait_for_timeout(500)
    sent = [json.loads(u) for m, u in os_calls if m == "BODY"]
    check("an older version" in second and sent == [{"version": "3.29.0.9", "confirm": "3.29.0.9 chiappa images.example.com", "confirmed": "os-install"}],
          "an older version is confirmed again, and the press is sent with its words: %s" % sent)
    # one bar: the download is its first half; Cancel stops it
    slotrow("Installing into slot A").get_by_text("Step 1 of 3: downloading from reMarkable, 50% of 500 MB").wait_for(timeout=15000)
    slotrow("Installing into slot A").get_by_role("button", name="Cancel").click()
    slotrow("Software versions").get_by_text("The last install was cancelled before the tablet had the image.").wait_for(timeout=15000)
    check(any(m == "POST" and u.endswith("/os/install/cancel") for m, u in os_calls), "Cancel stops it: %s" % os_calls)
    # once the tablet has the whole image, nothing stops it
    slots["job"] = {"kind": "os-install", "done": 524288000, "total": 524288000, "ended": "", "error": "", "step": 2, "steps": 3, "step_name": "send", "cancellable": False}
    page.reload()
    slotrow("Installing into slot A").get_by_text("Step 2 of 3: sending to the tablet, 100% of 500 MB").wait_for(timeout=15000)
    check(slotrow("Installing into slot A").get_by_role("button", name="Cancel").count() == 0, "no Cancel once the tablet has the image")
    slots.update({"job": dict(slots["job"], ended="started"), "install": "running"})
    page.reload()
    slotrow("Installing into slot A").get_by_text("Step 3 of 3: the tablet's updater writes slot A.").wait_for(timeout=15000)
    # ended: read once, then Reboot to finish the install, a press of its own
    slots["install"] = "done"
    page.get_by_text("Installed into slot A. Reboot to finish the install.").wait_for(timeout=15000)
    slots["job"] = None
    slotrow("Reboot to finish the install").get_by_role("button", name="Reboot").click()
    # the confirmation's text, once its dialog shows it whole
    page.locator("dialog[open] .sheet-text").last.wait_for(timeout=15000)
    reboot_text = page.locator("dialog[open]").last.inner_text()
    page.locator("dialog[open]").last.get_by_role("button", name="Reboot").click()
    page.wait_for_timeout(500)
    check(any(u.endswith("/os/done") for m, u in os_calls) and "checks slot A once more" in reboot_text and "boots 3.28.0.2 from slot A" in reboot_text and "switches back to slot B" in reboot_text and any(m == "POST" and u.endswith("/os/reboot/2?confirmed=os-reboot") for m, u in os_calls),
          "an install that ended is read once, and Reboot asks first and is sent confirmed: %s" % reboot_text)
    # the battery is said next to Install; while another action holds the tablet the page says which, and waits
    slots.update({"pending": False, "next": 3, "install": "none", "job": None, "battery": {"percent": 39, "charging": False}, "heldBy": "a backup"})
    page.reload()
    slotrow("Waiting for the tablet").wait_for(timeout=15000)
    check("A backup runs on this tablet now" in slotrow("Waiting for the tablet").inner_text() and slotrow("Software versions").get_by_role("button", name="From a file").is_disabled()
          and "Battery 39%: plug in the charger, or wait until 50%, to install." in slotrow("Software versions").inner_text(),
          "a held tablet is named, Install waits, and the battery is said: %s" % slotrow("Software versions").inner_text())
    # a read holding it is not shown: Install waits for it by itself
    slots.update({"battery": {"percent": 76, "charging": True}, "heldBy": "a read of the slots"})
    page.reload()
    slotrow("Software versions").get_by_text("Battery 76%, charging.").wait_for(timeout=15000)
    check(slotrow("Waiting for the tablet").count() == 0, "a read of the tablet is not shown as holding it")
    del slots["heldBy"], slots["battery"]
    # From a file: the same steps from the send on
    page.reload()
    slotrow("Software versions").get_by_role("button", name="From a file").wait_for(timeout=15000)
    osgroup.get_by_label("Software image").set_input_files({"name": "update.swu", "mimeType": "application/octet-stream", "buffer": b"x"})
    page.get_by_text("is not a reMarkable image").wait_for(timeout=15000)
    # an image older than the running one is asked for a second time, on its own, and sent only then
    osgroup.get_by_label("Software image").set_input_files({"name": "remarkable-production-image-3.29.0.9-chiappa-public.swu", "mimeType": "application/octet-stream", "buffer": b"image"})
    page.locator("dialog[open]").get_by_role("button", name="Install into slot A").click()
    older_text = page.locator("dialog[open]").last.inner_text()
    page.locator("dialog[open]").last.get_by_role("button", name="Cancel").click()
    check("Install an older version?" in older_text and "older than 3.29.1.0" in older_text and not any(m == "PUT" for m, u in os_calls),
          "an older image is asked for again on its own, and not sent when declined: %s" % older_text)
    osgroup.get_by_label("Software image").set_input_files({"name": "remarkable-production-image-3.30.0.1-chiappa-public.swu", "mimeType": "application/octet-stream", "buffer": b"image"})
    confirm_text = page.locator("dialog[open]").inner_text()
    page.locator("dialog[open]").get_by_role("button", name="Install into slot A").click()
    slotrow("Installing into slot A").wait_for(timeout=15000)
    check("Install 3.30.0.1 into slot A?" in confirm_text and "cannot be stopped once it writes" in confirm_text and "link the tablet again" in confirm_text and "downgrade" not in "".join(u for m, u in os_calls) and any(m == "PUT" and "/os/image?name=remarkable-production-image-3.30.0.1-chiappa-public.swu&confirmed=os-install" in u for m, u in os_calls),
          "an image is installed only once confirmed, with its version and that it cannot be stopped: %s" % os_calls)
    page.unroute("**/ui/api/tablets/*/os**")
    page.unroute("**/ui/api/mods/tablets/*/check-os/*")
    # Over Tailscale: asked first, saying what it starts; then the server says the address it reaches
    tailnet_calls = []
    def answer_tailnet(r):
        tailnet_calls.append(r.request.url)
        mine["tailnet"] = r.request.url.endswith("/on")
        r.fulfill(status=200, content_type="application/json", body=json.dumps({"on": mine["tailnet"], "running": True, "address": "100.100.1.2:2222", "reached": True}))
    page.route("**/ui/api/tablets/*/tailnet/*", answer_tailnet)
    manage = folder("Manage")
    managerow = lambda name: manage.locator(".ob-row", has=page.locator("strong").filter(has_text=re.compile("^%s$" % name)))
    check(managerow("Tablet's key").count() == 0, "no key row before a key is pinned")
    mine["fingerprint"] = "SHA256:CHANGE_ME"
    manage = folder("Manage")
    managerow("Tablet's key").wait_for(timeout=15000)
    check(manage.get_by_label("The tablet's key").inner_text().strip() == "SHA256:CHANGE_ME", "Manage shows the pinned key's fingerprint to compare")
    managerow("Over Tailscale").get_by_role("button", name="Turn on").click()
    confirm_text = page.locator("dialog[open]").inner_text()
    page.locator("dialog[open]").get_by_role("button", name="Turn on").click()
    page.get_by_text("Reached at 100.100.1.2:2222").wait_for(timeout=15000)
    check("port 2222" in confirm_text and "no passwords" in confirm_text and "away from home" not in manage.inner_text() and tailnet_calls[-1].endswith("/tailnet/on"), "Over Tailscale asks first, naming the port and that it takes no passwords; it works at home too")
    managerow("Over Tailscale").get_by_role("button", name="Turn off").wait_for(timeout=15000)
    managerow("Over Tailscale").get_by_role("button", name="Turn off").click()
    page.get_by_text("Not reached over Tailscale any more").wait_for(timeout=15000)
    check(tailnet_calls[-1].endswith("/tailnet/off"), "Turn off runs at once")
    page.unroute("**/ui/api/tablets/*/tailnet/*")
    # switched on the tablet itself: its switch stops the update service at once and writes its settings later; the
    # live read shows Off from the service, with no refresh
    osgroup = folder("Software")
    switch = osgroup.get_by_role("switch", name="Automatic updates")
    reads.clear()
    mine["system"]["engine"] = "inactive"
    page.wait_for_timeout(16000)
    check(len(reads) >= 1 and not switch.is_checked(), "a switch turned off on the tablet shows within one live read, without a refresh")
    mine["system"]["engine"] = "active"
    mine["system"].update({"pending": "1", "next": "/dev/mmcblk0p2", "autoupdate": "off", "engine": "inactive", "mods": "no", "vellumos": "3.28.0.1", "hashtabos": "3.28.0.1"})
    mine["reach"] = "unreachable"
    page.reload()
    page.get_by_text("Installs at the next restart.").wait_for(timeout=15000)
    check(marks("Update") == ["Waiting"] and "The next start uses mmcblk0p2." in osgroup.inner_text() and not switch.is_checked(), "a waiting update, the other slot and automatic updates off are said as they are")
    interface = folder("Interface")
    check(marks("Mods") == ["Not running"] and marks("Hash table") == ["Rebuild"] and "Built for 3.28.0.1; the tablet runs 3.29.1.0." in interface.inner_text() and marks("Vellum") == ["Upgrade"], "mods not running, a hash table built for another software and Vellum set up on another are said, in yellow and red")
    front()
    check(head() == ["Not reachable"] and page.locator(".tablet-page .state-row").first.locator(".mark.unknown").count() == 1, "a tablet that does not answer is Not reachable, in grey")
    mine["system"].pop("hashtabos")
    mine["system"]["hashtab"] = "no"
    # another host key answered: the page says so and offers only the deliberate Forget this tablet
    mine["reach"] = "changed"
    page.reload()
    page.locator(".tablet-page .state-row").first.get_by_role("button", name="Forget this tablet").wait_for(timeout=15000)
    check(head() == ["Host key changed"] and page.locator(".tablet-page .state-row").first.get_by_role("button", name="Link again").count() == 0, "a changed host key is said in red, with Forget this tablet and no Link again")
    mine["reach"] = "relink"
    page.reload()
    page.locator(".tablet-page .state-row").first.get_by_role("button", name="Link again").wait_for(timeout=15000)
    # Link again uses the link's own key, never the password; link software too old for that gets the command once
    relinks = []
    page.route("**/relink", lambda r: (relinks.append(r.request.post_data), r.fulfill(status=400, content_type="application/json", body=json.dumps({"error": "the link on the tablet is older than this server: link it again", "reach": "relink"}))))
    page.locator(".tablet-page .state-row").first.get_by_role("button", name="Link again").click()
    again = page.locator("dialog[open]")
    again.locator(".link-ways").wait_for(timeout=10000)
    check(len(relinks) == 1 and not relinks[0] and "command" not in again.inner_text().lower(),
          "Link again sends no password and, for link software too old, opens the link's three ways, with no command: %s" % relinks)
    again.get_by_role("button", name="Cancel").click()
    page.unroute("**/relink")
    page.route("**/relink", lambda r: r.fulfill(status=200, content_type="application/json", body=json.dumps(dict(mine, reach="ok"))))
    page.locator(".tablet-page .state-row").first.get_by_role("button", name="Link again").click()
    page.get_by_text("Linked, software 3.29.1.0").wait_for(timeout=10000)
    check(page.locator("dialog[open]").count() == 0, "Link again over the key needs no dialog at all")
    page.unroute("**/relink")
    folder("Interface")
    check(marks("Hash table") == ["Missing"] and page.locator(".ob-row", has_text="Hash table").locator(".mark.bad").count() == 1, "no hash table is Missing, in red")
    mine["reach"] = "ok"
    del mine["system"]
    osgroup = folder("Software")
    page.locator(".ob-row", has_text="Software").get_by_text("3.29.1.0").wait_for(timeout=15000)
    check(osgroup.locator(".ob-row").count() == 1 and osgroup.get_by_role("switch").count() == 0, "with nothing read yet, Software shows the software only")
    folder("Cloud")
    page.locator(".ob-row", has_text="Cloud proxy").get_by_role("button", name="Reconnect").click()
    page.locator("dialog[open]").get_by_role("button", name="Reconnect and restart").click()
    link_buttons = "() => [...document.querySelectorAll('.tablet-section button')]"
    page.wait_for_function("() => (%s)().length > 0 && [...(%s)()].every((b) => b.disabled)" % (link_buttons, link_buttons), timeout=10000)
    check(len(held_action) == 1, "while an action runs on the tablet, every button of the link waits")
    held_action[0].fulfill(status=200, content_type="application/json", body='{}')
    page.wait_for_function("() => [...(%s)()].every((b) => !b.disabled)" % link_buttons, timeout=10000)
    check(True, "the buttons come back once the action ends")
    page.unroute("**/actions/reapply")
    # the software changed since the patches and proxy went on: one line with one button, run on the owner's press
    # only: asked first, then the patches, then the proxy, whose installer restarts the interface
    redone = []
    page.route(re.compile(r".*/actions/(install-patches|reapply|restart|vellum-reenable)(\?.*)?$"), lambda r: (redone.append(r.request.url.split("/actions/")[1]) if r.request.method == "POST" else None, r.fulfill(status=200, content_type="application/json", body="{}")))
    mine["softwareChanged"] = {"from": "3.22.0.64", "to": "3.29.1.0", "left": ["patches", "proxy"]}
    cloud = folder("Cloud")
    changed_row = cloud.locator(".ob-row", has_text="Software changed to 3.29.1.0")
    changed_row.wait_for(timeout=15000)
    check([b.strip() for b in changed_row.get_by_role("button").all_inner_texts()] == ["Reconnect"] and "Reconnect to put the cloud connection and patches back" in changed_row.inner_text() and "From 3.22.0.64." in changed_row.inner_text(),
          "a changed software is one line with one Reconnect button: %s" % changed_row.inner_text())
    page.wait_for_timeout(500)
    check(redone == [], "nothing is re-applied by itself: %s" % redone)
    changed_row.get_by_role("button", name="Reconnect").click()
    asked = page.locator("dialog[open]").inner_text()
    page.locator("dialog[open]").get_by_role("button", name="Cancel").click()
    check("Reconnect after the update to 3.29.1.0?" in asked and "reinstalls the patches" in asked and "reconnects the cloud proxy" in asked and redone == [], "Reconnect asks first and names both, and runs nothing when declined")
    changed_row.get_by_role("button", name="Reconnect").click()
    page.locator("dialog[open]").get_by_role("button", name="Reconnect").click()
    page.get_by_text("The cloud connection and patches are set up again").wait_for(timeout=10000)
    # with Vellum on the tablet its packages are re-enabled between the two
    vellum = ["vellum-reenable"] if mine.get("system", {}).get("vellum") == "yes" else []
    check(redone == ["install-patches?replace=true"] + vellum + ["reapply?replace=true"], "the patches first, then the proxy: %s" % redone)
    # only the patches left: they are written, and the interface restarts to load them
    redone.clear()
    mine["softwareChanged"] = {"from": "3.22.0.64", "to": "3.29.1.0", "left": ["patches"]}
    cloud = folder("Cloud")
    changed_row = cloud.locator(".ob-row", has_text="Software changed to 3.29.1.0")
    changed_row.get_by_role("button", name="Reconnect").click()
    page.locator("dialog[open]").get_by_role("button", name="Reconnect").click()
    page.get_by_text("The cloud connection and patches are set up again").wait_for(timeout=10000)
    check(redone == ["install-patches?replace=true"] + vellum + ["restart"], "without the proxy, the interface restarts on its own step: %s" % redone)
    # a restart into the other slot on the same software: Reconnect, which names what Restart does not bring back
    redone.clear()
    mine["softwareChanged"] = {"from": "3.29.1.0", "to": "3.29.1.0", "left": ["patches", "proxy"], "slot": 2, "slotFrom": 3}
    cloud = folder("Cloud")
    slot_row = cloud.locator(".ob-row", has_text="Restarted into slot A")
    slot_row.wait_for(timeout=15000)
    check([b.strip() for b in slot_row.get_by_role("button").all_inner_texts()] == ["Reconnect"] and "From slot B" in slot_row.inner_text() and "Restart brings the mods back" in slot_row.inner_text(),
          "a change of slot is one line with one Reconnect button: %s" % slot_row.inner_text())
    slot_row.get_by_role("button", name="Reconnect").click()
    asked = page.locator("dialog[open]").inner_text()
    page.locator("dialog[open]").get_by_role("button", name="Reconnect").click()
    page.get_by_text("The cloud connection and patches are set up again").wait_for(timeout=10000)
    check("Reconnect in slot A?" in asked and redone == ["install-patches?replace=true"] + vellum + ["reapply?replace=true"], "Reconnect asks first, then the patches and the proxy: %s %s" % (asked, redone))
    del mine["softwareChanged"]
    folder("Cloud")
    page.wait_for_timeout(300)
    check(page.locator(".ob-row", has_text="Software changed to").count() == 0, "once nothing waits, the line is gone")
    page.unroute(re.compile(r".*/actions/(install-patches|reapply|restart|vellum-reenable)(\?.*)?$"))
    page.unroute("**/ui/api/tablets/*/check*")
    page.unroute("**/ui/api/tablets")
    page.get_by_role("link", name="Devices").first.click()
    added = []
    note_add = lambda r: added.append(r.url) if r.method == "POST" and r.url.endswith("/ui/api/tablets") else None
    page.on("request", note_add)
    gap = page.evaluate("() => { const b = document.querySelector('.ob-actions'), g = b && b.previousElementSibling; return b && g ? b.getBoundingClientRect().top - g.getBoundingClientRect().bottom : null }")
    check(gap is not None and gap >= 16, "Add a tablet stands apart from the device list: %s px" % gap)
    page.get_by_role("button", name="Add a tablet").click()
    dialog = page.locator("dialog[open]")
    dialog.locator(".link-ways").wait_for(timeout=15000)
    check(dialog.locator(".link-ways button").count() == 3 and dialog.locator(".stepper li.now").inner_text().endswith("Link"), "Add a tablet begins with the ways to link, its first step")
    bodies = dialog.locator(".step-body").evaluate_all("(b) => b.filter((e) => e.offsetParent !== null).map((e) => e.dataset.step)")
    check(bodies == ["link"] and dialog.locator(".stepper li.done").count() == 0, "Add a tablet shows the one step's content, Link's: %s" % bodies)
    # the page renders again on a live event while the dialog is open: the dialog keeps its one link
    for _ in range(2):
        page.evaluate("() => window.dispatchEvent(new CustomEvent('rmfakecloud:changed', {detail: {kind: 'device.paired'}}))")
        page.wait_for_timeout(700)
    page.remove_listener("request", note_add)
    begun = page.evaluate("async () => (await (await fetch('/ui/api/tablets')).json()).links")
    check(len(added) == 1 and len(begun) == 1, "Add a tablet begins one link however often the page renders: %s, %s" % (added, begun))
    dialog.get_by_role("button", name="Cancel").click()
    pending = page.evaluate("async () => (await (await fetch('/ui/api/tablets')).json()).links")
    check(all(not l["linked"] for l in pending) and page.locator("button.device-row:has-text('Not paired yet')").count() == 0, "a tablet not linked yet is not listed: %s" % pending)
    page.go_back()
    other = page.evaluate("async (d) => (await fetch('/ui/api/tablets/' + d + '/actions/anything')).status", device)
    check(other == 404, "only the link's named actions exist: %s" % other)
    # a tablet Pair waits for: its page shows the step left on the tablet and no Pair to press, after a reload too
    waiting = {"device": "new-0123456789ab", "linked": True, "unpaired": True, "current": True, "version": "3.29.1.0", "product": "reMarkable Paper Pro Move", "pairing": {"left": 250, "token": True, "code": ""}, "pairExpired": False, "fingerprint": "SHA256:CHANGE_ME"}
    listed = [waiting]
    page.route("**/ui/api/tablets", lambda r: r.fulfill(status=200, content_type="application/json", body=json.dumps({"links": listed})))
    page.goto(base + "/devices/new-0123456789ab")
    held = page.locator(".ob-row:has-text('Waiting for the tablet')")
    held.wait_for(timeout=15000)
    step = held.inner_text()
    check(held.get_by_role("button", name="Pair").count() == 0 and "disconnect, then pair" in step, "while Pair waits for the tablet, its page says the one step left and Pair waits: %s" % step)
    kept = page.locator(".ob-row", has_text="Tablet's key").inner_text()
    check("SHA256:CHANGE_ME" in kept and "pinned" in kept, "the tablet's key stays to read on its page after the link: %s" % kept)
    # its steps: linked and paired, now on the tablet
    held.get_by_role("button", name="Steps").click()
    sheet = page.locator("dialog[open]")
    sheet.locator(".stepper li.now").wait_for(timeout=5000)
    now = sheet.locator(".stepper li.now").inner_text()
    done = sheet.locator(".stepper li.done svg").count()
    bodies = sheet.locator(".step-body").evaluate_all("(b) => b.filter((e) => e.offsetParent !== null).map((e) => e.dataset.step)")
    pinned = sheet.locator(".pinned-key").inner_text()
    check(pinned == "Tablet key SHA256:CHANGE_ME, pinned", "Pair's steps keep the tablet's key in one line: %s" % pinned)
    check(now.endswith("On the tablet") and done == 2 and "disconnect, then pair" in sheet.inner_text(), "Pair's steps wait on the tablet's step, the two before it ticked: %s, %s done" % (now, done))
    check(bodies == ["tablet"] and sheet.locator(".step-body .spinner").count() == 1 and sheet.locator("button.primary").count() == 0, "while it waits, the dialog shows only the tablet's step: a spinner and one line: %s" % bodies)
    # the tablet pairs: its link becomes the device's, and the dialog says so with all three steps ticked
    listed.clear()
    sheet.get_by_text("The tablet is paired").wait_for(timeout=10000)
    ticked = sheet.locator(".stepper li.done svg").count()
    buttons = [b.strip() for b in sheet.get_by_role("button").all_inner_texts()]
    check(ticked == 3 and sheet.locator(".spinner").count() == 0 and buttons == ["Done"], "once the tablet pairs, all three steps are ticked and Done is the one button: %s ticked, %s" % (ticked, buttons))
    sheet.get_by_role("button", name="Done").click()
    page.unroute("**/ui/api/tablets")
    page.goto(base + "/devices/" + device + "/manage")
    page.get_by_role("button", name="Rename", exact=True).wait_for(timeout=15000)
    page.get_by_role("button", name="Rename", exact=True).click()
    page.locator("dialog input[type=text]").fill("Work laptop")
    page.get_by_role("button", name="Save name").click()
    page.wait_for_selector(".crumbs:has-text('Work laptop')", timeout=15000)
    check(True, "a device is renamed")
    page.get_by_role("link", name="Devices").first.click()
    page.wait_for_selector("button.device-row:has-text('Work laptop')", timeout=15000)
    check(True, "the list shows the new name")
    page.get_by_role("button", name="Other ways to connect").click()
    page.get_by_role("button", name="Pair with a code").click()
    page.wait_for_function("() => /^[a-z]{8}$/.test(document.querySelector('output')?.innerText || '')", timeout=15000)
    first = page.inner_text("output")
    page.get_by_role("button", name="New code").click()
    page.wait_for_function("(old) => { const t = document.querySelector('output').innerText; return t && t !== old; }", arg=first, timeout=15000)
    check(True, "New code replaces the pairing code")
    page.goto(base + "/connect")
    page.wait_for_url("**/devices", timeout=15000)
    check(True, "the old /connect address still works")

    page.goto(base + "/integrations?oauth_error=the%20provider%20says%3A%20no")
    page.wait_for_selector("text=Could not connect: the provider says: no", timeout=15000)
    check(page.url.endswith("/connections"), "coming back from a refused sign-in, at the old address, shows why and tidies the address")
    page.get_by_role("button", name="Add a connection").click()
    page.locator("dialog input[name=name]").fill("Shelf")
    kind("Folder on the server")
    page.locator("dialog input[name=path]").fill("/tmp")
    page.locator("dialog").get_by_role("button", name="Add a connection").click()
    page.wait_for_selector("dialog .notice.error", timeout=15000)
    check(".userprofile" in page.inner_text("dialog .notice.error"), "a refused integration says why, in the dialog")
    kind("FTP")
    check(page.locator("dialog .notice.error").count() == 0, "choosing another kind clears the last error")
    check(page.locator("dialog input[name=insecure]").count() == 1, "an FTP integration can accept a self-signed certificate")
    kind("Dropbox")
    check(page.locator("dialog").get_by_role("button", name="Connect Dropbox").is_enabled(), "Dropbox is connected by signing in when the server has an app")
    kind("Google Drive")
    guide = page.locator("dialog .setup")
    check(guide.locator(".setup-steps li").count() >= 4 and "/ui/api/integrations/oauth/callback" in guide.inner_text(), "without an app the dialog walks the administrator through the setup")
    page.locator("dialog button[name=provider]").click()
    listed = page.locator("dialog [role=listbox].menu")
    check(listed.locator("[role=option]", has_text="Google Drive (needs setup)").count() == 1, "a provider without an app is marked among the kinds")
    check(page.locator("dialog select").count() == 0 and listed.count() == 1, "the kind is chosen in the web ui's own dropdown, styled as its menus")
    page.keyboard.press("Escape")
    check(listed.count() == 0 and page.locator("dialog").count() == 1, "Escape closes the dropdown, not the dialog")
    page.mouse.move(0, 0)
    page.evaluate("() => document.activeElement && document.activeElement.blur()")
    look = """(sel) => { const c = getComputedStyle(document.querySelector(sel));
        return [c.backgroundColor, c.borderTopColor, c.borderTopWidth, c.borderTopLeftRadius, c.height].join(' '); }"""
    fields = page.locator("dialog input[type=text], dialog input[type=password]")
    if fields.count():
        sel = "dialog input[type=%s]" % fields.first.get_attribute("type")
        check(page.evaluate(look, sel) == page.evaluate(look, "dialog button[name=provider]"),
              "a text field looks as the dropdown beside it: %s / %s" % (page.evaluate(look, sel), page.evaluate(look, "dialog button[name=provider]")))
    page.locator("dialog button[name=provider]").focus()
    page.keyboard.press("ArrowDown")
    check(listed.count() == 1 and listed.locator("[role=option].at").count() == 1, "the dropdown opens from the keyboard")
    page.keyboard.press("Escape")
    sent = []
    page.on("request", lambda r: sent.append(r.url) if r.method != "GET" else None)
    guide.locator("input[name=setup-id]").fill("my-client-id")
    lines = guide.locator("pre").inner_text()
    check(lines == "RM_GOOGLE_CLIENT_ID=my-client-id\nRM_GOOGLE_CLIENT_SECRET=CHANGE_ME", "the keys typed fill in the .env lines to copy")
    check(not sent, "and they are not sent to the server")
    shot("integration-setup")
    check(page.locator("dialog").get_by_role("button", name="Connect Google Drive").is_disabled(), "and it can not be connected yet")
    kind("Slack")
    check(page.locator("dialog input[name=accesstoken]").count() == 1 and page.locator("dialog input[name=channel]").count() == 1, "Slack asks for a bot token and a channel")
    kind("Obsidian vault")
    check(page.locator("dialog input[name=name]").count() == 0 and page.locator("dialog .setup .setup-steps li").count() == 3, "an Obsidian vault is connected with LiveSync's setup URI, explained in three steps")
    page.locator("dialog textarea[name=setupuri]").fill("https://example.com/not-a-setup-uri")
    page.locator("dialog").get_by_role("button", name="Connect the vault").click()
    try:
        page.wait_for_selector("dialog .notice.error:has-text('not a LiveSync setup URI')", timeout=15000)
        check(True, "a wrong setup URI says what is wrong")
    except Exception:
        check(False, "a wrong setup URI says what is wrong: " + " | ".join(page.locator("dialog .notice").all_inner_texts()))
    if os.environ.get("E2E_OBSIDIAN_URI"):
        # with a vault to connect to (tests/livesync): the whole page
        page.locator("dialog textarea[name=setupuri]").fill(os.environ["E2E_OBSIDIAN_URI"])
        page.locator("dialog input[name=setuppass]").fill(os.environ.get("E2E_OBSIDIAN_PASS", ""))
        page.locator("dialog").get_by_role("button", name="Connect the vault").click()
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
        check(page.locator("tbody tr").count() == 1, "the vault under Import files has no row of its own in Connections")
        page.locator("tr.ob-open td.num").click()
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
        check(page.locator("tr.ob-open").count() == 0 and page.evaluate(listed) == 0, "the vault is disconnected, and leaves Import files")
        page.goto(base + "/connections")
        page.get_by_role("button", name="Add a connection").click()
    kind("Messaging webhook")
    page.locator("dialog input[name=endpoint]").fill("https://hooks.example.com/abc")
    page.locator("dialog").get_by_role("button", name="Add a connection").click()
    page.wait_for_selector("tr:has-text('Shelf')", timeout=15000)
    check("Messaging webhook" in row("Shelf").inner_text(), "an integration is added and listed")
    shot("integrations")
    # a row opens like Obsidian's and Paprika's: a click on it shows its settings, with Remove inside
    check(row("Shelf").get_by_role("button", name="Edit").count() == 0 and row("Shelf").get_by_role("button", name="Remove").count() == 0, "a row has no buttons of its own")
    row("Shelf").click()
    check(page.locator("dialog input[name=endpoint]").input_value() == "https://hooks.example.com/abc", "a click on the row opens its settings as saved")
    page.locator("dialog").get_by_role("button", name="Cancel").click()
    row("Shelf").get_by_role("button", name="Shelf").click()
    page.locator("dialog").get_by_role("button", name="Remove").click()
    page.get_by_text('Remove "Shelf"?').wait_for(timeout=15000)
    page.locator("dialog").get_by_role("button", name="Remove").last.click()
    page.wait_for_selector("text=No connections yet", timeout=15000)
    check(True, "an integration is removed")
    # a NAS share: Test connection says plainly why it cannot connect, and the password never comes back
    page.get_by_role("button", name="Add a connection").click()
    kind("NAS (SMB share)")
    page.locator("dialog input[name=name]").fill("Books")
    page.locator("dialog input[name=address]").fill("127.0.0.1:1")
    page.locator("dialog input[name=share]").fill("books")
    page.locator("dialog input[name=username]").fill("reader")
    page.locator("dialog input[name=password]").fill("CHANGE_ME")
    page.locator("dialog").get_by_role("button", name="Test connection").click()
    page.wait_for_selector("dialog .nas-check", timeout=30000)
    check("Cannot connect" in page.inner_text("dialog .nas-check") and "refuses the connection" in page.inner_text("dialog .nas-check"),
          "Test connection says that the NAS refuses the connection: " + page.inner_text("dialog .nas-check"))
    page.locator("dialog").get_by_role("button", name="Add a connection").click()
    page.wait_for_selector("tr:has-text('Books')", timeout=15000)
    nas_listed = page.evaluate("async () => await (await fetch('/ui/api/integrations')).text()")
    check("CHANGE_ME" not in nas_listed and '"PasswordSet":true' in nas_listed, "a NAS's password is kept on the server and only said to be set")
    # the saved NAS is checked by itself after the save and again when the page opens: the row says why it cannot connect
    page.wait_for_selector("tr:has-text('Books') .nas-reason", timeout=30000)
    check("NAS (SMB share), cannot connect" in row("Books").inner_text() and "refuses the connection" in row("Books").inner_text(),
          "the saved NAS is checked after the save and its row says why it cannot connect: " + row("Books").inner_text())
    page.reload()
    page.wait_for_selector("tr:has-text('Books') .nas-reason", timeout=30000)
    check("not checked yet" not in row("Books").inner_text() and "refuses the connection" in row("Books").inner_text(),
          "the saved NAS is checked again when the page opens, without a press on Test connection")
    row("Books").click()
    check(page.locator("dialog input[name=password]").input_value() == "" and "Saved" in (page.locator("dialog input[name=password]").get_attribute("placeholder") or ""),
          "the edit dialog says the password is saved without showing it")
    page.locator("dialog").get_by_role("button", name="Cancel").click()
    # saved for another share with the password left empty: refused, so the saved one never goes to another place
    import json as _json
    books = [i for i in _json.loads(nas_listed) if i.get("Name") == "Books"][0]
    moved = {k.lower(): v for k, v in books.items() if isinstance(v, (str, bool))}
    moved.update({"share": "elsewhere", "password": ""})
    r = page.request.put(base + "/ui/api/integrations/" + books["ID"], data=_json.dumps(moved), headers={"Content-Type": "application/json", "X-RM-Request": "test"})
    check(r.status == 400 and "type the password" in r.text(), "a NAS saved for another share with an empty password is refused: %s %s" % (r.status, r.text()[:200]))
    # the row opens the settings again, where Remove is
    row("Books").click()
    page.locator("dialog").get_by_role("button", name="Remove").click()
    page.get_by_text('Remove "Books"?').wait_for(timeout=15000)
    page.locator("dialog").get_by_role("button", name="Remove").last.click()
    page.wait_for_selector("text=No connections yet", timeout=15000)
    page.get_by_role("button", name="Add a connection").click()
    page.locator("dialog button[name=provider]").click()
    kinds = " | ".join(page.locator("dialog [role=listbox] [role=option]").all_inner_texts())
    page.keyboard.press("Escape")
    check("Obsidian vault inbox" not in kinds and "Obsidian vault files" not in kinds, "the vault inbox is gone and the vault under Import files is a switch on the Obsidian page, not a kind")
    page.locator("dialog").get_by_role("button", name="Cancel").click()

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
    page.locator("tr", has_text="Obsidian").locator(".update-dot").wait_for(timeout=15000)
    check(True, "the Obsidian entry under Connections has the quiet dot while an update waits")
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
    page.get_by_role("button", name="Add a connection").click()
    kind("Paprika (pantry and groceries)")
    check(page.locator("dialog input[name=name]").count() == 0 and page.locator("dialog input[name=paprikapassword][type=password]").count() == 1, "Paprika is connected with the account's e-mail address and password")
    page.locator("dialog input[name=paprikaemail]").fill("cook@example.com")
    page.locator("dialog input[name=paprikapassword]").fill("not-the-password")
    page.locator("dialog").get_by_role("button", name="Connect Paprika").click()
    try:
        page.wait_for_selector("dialog .notice.error:has-text('Paprika refused')", timeout=15000)
        check(True, "a login Paprika refuses says so and is not kept")
    except Exception:
        check(False, "a login Paprika refuses says so: " + " | ".join(page.locator("dialog .notice").all_inner_texts()))
    page.locator("dialog input[name=paprikapassword]").fill("CHANGE_ME_e2e_only")
    page.locator("dialog").get_by_role("button", name="Connect Paprika").click()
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
    page.wait_for_selector("tr.pk-open", timeout=15000)
    check("cook@example.com" in page.locator("tr.pk-open").inner_text() and page.locator("tr.pk-open .ig-dot.on").get_attribute("aria-label") == "Status: On" and "running" not in page.locator("tr.pk-open").inner_text().lower(), "Integrations lists Paprika with its account and a dot for how it is doing")
    page.locator("tr.pk-open td.num").click()
    page.wait_for_url("**/connections/paprika", timeout=15000)
    page.locator(".ob-nav", has_text="Advanced").click()
    page.get_by_role("button", name="Disconnect").click()
    page.locator("dialog").get_by_role("button", name="Disconnect").click()
    page.wait_for_url("**/connections", timeout=15000)
    page.wait_for_selector("text=No connections yet", timeout=15000)
    check(page.request.get(base + "/paprika/api/state", headers={"Authorization": "Bearer " + token}).status == 401, "disconnecting ends the app's token")

    # the package manager: added from Integrations; with a linked tablet (answered here) its folders list Vellum's
    # packages, each in one of four states, and an install shows what it brings before it runs
    page.get_by_role("button", name="Add a connection").click()
    kind("Mods (for the tablet)")
    page.locator("dialog").get_by_role("button", name="Add mods").click()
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

    # the server's own update check, answered here without the network: the sidebar line, the commands, the switch
    upd = {"auto": True, "checkedAt": 1700000000, "running": "1.1.0", "available": None, "commands": ["docker compose pull", "docker compose up -d"]}
    upd_asked = []
    def answer_updates(r):
        upd_asked.append((r.request.method, r.request.url.split("/ui/api/")[1], r.request.post_data))
        if r.request.method == "PUT":
            upd["auto"] = json.loads(r.request.post_data)["auto"]
        if r.request.method == "POST":
            upd["available"] = "1.2.0"
        r.fulfill(status=200, content_type="application/json", body=json.dumps(upd))
    page.route("**/ui/api/admin/updates**", answer_updates)
    # the update check has a tab of its own, before Server log
    page.goto(base + "/admin")
    tabs = page.get_by_role("tab").all_inner_texts()
    check(tabs == ["Users", "Fonts and templates", "Updates", "Server log"] and page.get_by_text("Version 1.1.0").count() == 0, "Users and server has four tabs, and the update check is not above them: %s" % tabs)
    page.get_by_role("tab", name="Updates").click()
    page.get_by_text("Version 1.1.0").wait_for(timeout=15000)
    updates = page.locator(".ob-group", has_text="Updates")
    check(page.locator(".server-update").count() == 0 and updates.locator("pre").count() == 0, "no update: no sidebar line and no commands")
    updates.get_by_role("button", name="Check for updates").click()
    updates.get_by_text("Update available: 1.2.0").wait_for(timeout=15000)
    page.locator(".server-update", has_text="Update available: 1.2.0").wait_for(timeout=15000)
    check(page.locator(".server-update").get_attribute("href").endswith("/settings/server#updates"), "the top bar's line opens the Updates tab")
    check(updates.get_by_label("Commands to update").inner_text() == "docker compose pull\ndocker compose up -d", "an update shows the two commands to run on the host")
    page.context.grant_permissions(["clipboard-read", "clipboard-write"])
    updates.get_by_role("button", name="Copy").click()
    copied = page.evaluate("navigator.clipboard.readText()").replace("\r\n", "\n")
    check(copied == "docker compose pull\ndocker compose up -d", "Copy puts the two commands on the clipboard: %r" % copied)
    updates.get_by_role("switch", name="Check automatically").click()
    page.wait_for_timeout(300)
    check(("PUT", "admin/updates", '{"auto":false}') in upd_asked, "the switch turns the automatic check off: %s" % upd_asked)
    page.unroute("**/ui/api/admin/updates**")
    # the server's own answer again: nothing checked here, so no update and no commands on the page
    page.reload()
    check(page.get_by_role("tab", name="Updates").get_attribute("aria-selected") == "true", "a reload stays on the tab the address names")
    page.get_by_role("tab", name="Users").click()
    page.wait_for_selector("tr:has-text('test')", timeout=15000)
    check(True, "admin page lists the user")
    page.get_by_role("button", name="Add user").click()
    page.locator("dialog input[name=userid]").fill("guest")
    page.locator("dialog input[name=email]").fill("guest@example.com")
    page.locator("dialog input[name=newPassword]").fill("guestpass")
    page.locator("dialog").get_by_role("button", name="Add user").click()
    page.wait_for_selector("tr:has-text('guest')", timeout=15000)
    row_action("guest", "Make admin")
    page.locator("dialog").get_by_role("button", name="Make admin").click()
    page.wait_for_function("() => [...document.querySelectorAll('tr')].some(r => r.innerText.includes('guest') && r.innerText.includes('Admin'))", timeout=15000)
    check(True, "a user is added and made admin")
    shot("admin")
    # the user name can be changed; the password and role travel along
    row_action("guest", "Edit")
    page.locator("dialog input[name=userid]").fill("visitor")
    page.locator("dialog").get_by_role("button", name="Save changes").click()
    page.locator("dialog").get_by_role("button", name="Rename user").click()
    page.wait_for_selector("tr:has-text('visitor')", timeout=15000)
    check("Admin" in row("visitor").inner_text() and "guest@example.com" in row("visitor").inner_text(), "a user is renamed and keeps role and email")
    other = p.request.new_context()
    r = other.post(base + "/ui/api/login", data={"email": "visitor", "password": "guestpass"})
    old = other.post(base + "/ui/api/login", data={"email": "guest", "password": "guestpass"})
    check(r.status == 200 and old.status != 200, "the renamed user signs in with the new name only")
    other.dispose()
    row_action("visitor", "Delete user")
    page.locator("dialog").get_by_role("button", name="Delete user").click()
    page.wait_for_function("() => ![...document.querySelectorAll('tr')].some(r => r.innerText.includes('visitor'))", timeout=15000)
    check(True, "a user is deleted")
    # page templates: a .template file is added, listed and removed; a file that is not one is refused
    # templates and fonts serve every tablet, so they have one tab here: fetched from a linked tablet, or added by hand
    page.get_by_role("tab", name="Fonts and templates").click()
    # the templates and the fonts are two folders, closed until one is opened to its whole list
    page.wait_for_selector("button.ob-nav:has-text('0 templates')", timeout=15000)
    folders = [t.split("\n")[0] for t in page.locator(".ob-group", has_text="On this server").locator("button.ob-nav").all_inner_texts()]
    check(folders == ["Page templates", "Fonts"] and "The free fonts" in page.locator("button.ob-nav", has_text="Fonts").inner_text() and page.locator("table").count() == 0,
          "the tab has two folders, closed, with their counts: %s" % folders)
    check(page.get_by_role("tab", name="Page templates").count() == 0 and page.get_by_role("tab", name="Fonts", exact=True).count() == 0, "templates and fonts share one tab")
    from_tablet = page.locator(".ob-group", has_text="From a tablet")
    from_tablet.wait_for(timeout=15000)
    check(page.locator("pre").count() == 0 and (from_tablet.get_by_text("No tablet is linked").count() == 1 or from_tablet.get_by_role("button", name="templates").count() == 1), "the tab fetches from a linked tablet, or says none is linked, with no command: %s" % from_tablet.inner_text())
    import json, os, tempfile
    tmp = tempfile.mkdtemp()
    good = os.path.join(tmp, "E2E Lines.template")
    with open(good, "w") as f:
        json.dump({"orientation": "portrait", "constants": [{"pitch": 70}], "items": [{"type": "group",
                   "boundingBox": {"x": 0, "y": 140, "width": "templateWidth", "height": "pitch"}, "repeat": {"rows": "down"},
                   "children": [{"type": "path", "data": ["M", 0, 0, "L", "parentWidth", 0]}]}]}, f)
    broken = os.path.join(tmp, "Broken.template")
    with open(broken, "w") as f:
        f.write("not a template")
    page.locator("button.ob-nav", has_text="Page templates").click()
    page.wait_for_selector("text=No templates added yet", timeout=15000)
    page.locator("input[type=file][accept='.template']").set_input_files([good, broken])
    page.wait_for_selector("tr:has-text('E2E Lines')", timeout=15000)
    # back: the folder row counts it
    page.locator(".folder-head").get_by_role("button", name="Fonts and templates").click()
    page.wait_for_selector("button.ob-nav:has-text('1 template')", timeout=15000)
    page.locator("button.ob-nav", has_text="Page templates").click()
    page.wait_for_selector("tr:has-text('E2E Lines')", timeout=15000)
    check(True, "an added template is listed, and its folder counts it")
    page.wait_for_selector("text=Broken.template", timeout=15000)
    check(page.locator("tr", has_text="Broken").count() == 0, "a file that is not a template is refused and named")
    listed = page.evaluate("async () => (await (await fetch('/ui/api/templates')).json()).templates.map(t => t.name)")
    check(listed == ["E2E Lines"], "the server keeps the template: %s" % listed)
    row("E2E Lines").get_by_role("button", name="Remove E2E Lines").click()
    page.locator("dialog").get_by_role("button", name="Remove").click()
    page.wait_for_selector("text=No templates added yet", timeout=15000)
    check(True, "a template is removed")
    # files dropped on the tab are added; what is not a .template file in a dropped folder is left out
    dropped = page.evaluate("""async (text) => {
        const dt = new DataTransfer();
        dt.items.add(new File([text], 'E2E Grid.template'));
        dt.items.add(new File([text], 'E2E Dots.template'));
        dt.items.add(new File(['x'], 'notes.txt'));
        const zone = document.querySelector('.template-drop');
        zone.dispatchEvent(new DragEvent('dragover', {bubbles: true, cancelable: true, dataTransfer: dt}));
        await new Promise((r) => requestAnimationFrame(() => setTimeout(r, 50)));
        const hint = !!document.querySelector('.template-drop.over');
        zone.dispatchEvent(new DragEvent('drop', {bubbles: true, cancelable: true, dataTransfer: dt}));
        return hint;
    }""", open(good).read())
    check(dropped, "dragging over the templates tab shows where to drop")
    page.wait_for_selector("tr:has-text('E2E Grid')", timeout=15000)
    page.wait_for_selector("tr:has-text('E2E Dots')", timeout=15000)
    listed = page.evaluate("async () => (await (await fetch('/ui/api/templates')).json()).templates.map(t => t.name)")
    check(listed == ["E2E Dots", "E2E Grid"], "dropped templates are added: %s" % listed)
    for n in ("E2E Dots", "E2E Grid"):
        row(n).get_by_role("button", name="Remove " + n).click()
        page.locator("dialog").get_by_role("button", name="Remove").click()
        page.wait_for_function("(n) => ![...document.querySelectorAll('tr')].some(r => r.innerText.includes(n))", arg=n, timeout=15000)
    # a long list, sorted by name, gets a filter box
    page.evaluate("""async (text) => {
        const dt = new DataTransfer();
        for (let i = 13; i >= 1; i--) dt.items.add(new File([text], 'E2E ' + String(i).padStart(2, '0') + '.template'));
        document.querySelector('.template-drop').dispatchEvent(new DragEvent('drop', {bubbles: true, cancelable: true, dataTransfer: dt}));
    }""", open(good).read())
    page.wait_for_selector("tr:has-text('E2E 13')", timeout=15000)
    names = [t.split("\t")[0].strip() for t in page.locator("tbody tr").all_inner_texts()]
    check(names == ["E2E %02d" % i for i in range(1, 14)], "the whole list is sorted by name: %s" % names)
    page.get_by_label("Filter the templates").fill("07")
    check(page.locator("tbody tr").count() == 1 and "1 of 13" in page.locator("thead").inner_text(), "a long list has a filter box")
    page.evaluate("async () => { for (let i = 1; i <= 13; i++) await fetch('/ui/api/templates/' + encodeURIComponent('E2E ' + String(i).padStart(2, '0')), {method: 'DELETE'}); }")
    page.locator(".folder-head").get_by_role("button", name="Fonts and templates").click()
    page.wait_for_selector("button.ob-nav:has-text('0 templates')", timeout=15000)
    # the fonts, in their own folder: none of the owner's own on a new server; a font of reMarkable Sans is added
    # and says which face it sets, another font is refused, and a font is removed. A free font renamed as the owner's
    # copy stands in for one: no reMarkable font is used.
    page.locator("button.ob-nav", has_text="Fonts").click()
    page.wait_for_selector("text=No fonts of your own", timeout=15000)
    folder = page.evaluate("async () => (await (await fetch('/ui/api/fonts')).json()).folder")
    check(folder.endswith("fonts") and folder in page.inner_text("main"), "the fonts tab names the folder: %s" % folder)
    import shutil
    plex = os.path.join(os.path.dirname(__file__), "..", "fixtures", "fonts", "IBMPlexSans-Medium.ttf")
    own = os.path.join(tmp, "reMarkableSans-Regular.ttf")
    other = os.path.join(tmp, "Other-Regular.ttf")
    shutil.copy(plex, own)
    shutil.copy(plex, other)
    page.locator("input[type=file][accept='.ttf,.otf,.ttc']").set_input_files([own, other])
    page.wait_for_selector("tr:has-text('reMarkableSans-Regular.ttf')", timeout=15000)
    check("Sans" in row("reMarkableSans-Regular.ttf").inner_text(), "an added font says which face it sets")
    page.wait_for_selector("text=Other-Regular.ttf: not a font of reMarkable", timeout=15000)
    check(page.locator("tr", has_text="Other-Regular").count() == 0, "a font that is no face typed text uses is refused and named")
    listed = page.evaluate("async () => (await (await fetch('/ui/api/fonts')).json()).files")
    check(listed == [{"file": "reMarkableSans-Regular.ttf", "face": "Sans"}], "the server keeps the font: %s" % listed)
    row("reMarkableSans-Regular.ttf").get_by_role("button", name="Remove reMarkableSans-Regular.ttf").click()
    page.locator("dialog").get_by_role("button", name="Remove").click()
    page.wait_for_selector("text=No fonts of your own", timeout=15000)
    check(True, "a font is removed")
    page.get_by_role("tab", name="Server log").click()
    page.wait_for_selector("pre", timeout=15000)
    check("level=" in page.inner_text("pre"), "admin page shows the server log")
    page.context.grant_permissions(["clipboard-read", "clipboard-write"])
    page.get_by_role("button", name="Copy all").click()
    page.wait_for_selector("text=/Copied \\d+ lines/", timeout=15000)
    copied = page.evaluate("() => navigator.clipboard.readText()")
    check(copied.strip() == page.inner_text("pre").strip(), "Copy all puts the whole log on the clipboard")

    page.goto(base + "/screenshare")
    page.wait_for_selector("h1:has-text('Screen share')", timeout=15000)
    check(True, "screen share page opens")
    page.goto(base + "/account")
    page.wait_for_selector("text=Change password", timeout=15000)
    check(True, "account page opens")

    # the component set, and the action pattern: ask with what the tablet will do, progress in place, a result that
    # stays; a failure toast stays until it is closed
    page.goto(base + "/design")
    page.wait_for_selector("h1:has-text('Components')", timeout=15000)
    check(page.locator(".k-tile").count() == 4, "the component page shows the four tiles")
    page.locator("[data-action]").get_by_role("button", name="Back up now").click()
    check(page.locator("dialog .k-what").first.inner_text().startswith("No restart"), "an action asks first and says what the tablet will do")
    page.locator("dialog").get_by_role("button", name="Back up", exact=True).click()
    page.locator("[data-action] .k-result").filter(has_text="Backed up").wait_for(timeout=10000)
    check(True, "the action shows its progress in place and a result line that stays")
    page.get_by_role("switch", name="Pretend the tablet is away").check()
    page.locator("[data-action]").get_by_role("button", name="Back up now").click()
    page.locator("dialog").get_by_role("button", name="Run when it is back").click()
    page.locator("[data-action] .k-result").filter(has_text="Queued").wait_for(timeout=10000)
    check(True, "an action the tablet can not run now is queued instead of refused")
    page.locator("[data-danger]").get_by_role("button", name="Unpair the demo").click()
    page.locator("dialog[open]").wait_for(timeout=5000)
    check(page.evaluate("() => document.activeElement.textContent") == "Cancel", "a dangerous action's dialog opens with Cancel focused")
    page.keyboard.press("Enter")
    page.locator("dialog[open]").wait_for(state="detached", timeout=5000)
    check(page.locator("[data-danger] .k-result").count() == 0, "Enter on a dangerous action's dialog just opened runs nothing")
    page.get_by_role("button", name="Show a failure").click()
    page.wait_for_timeout(4000)
    check(page.locator(".toast.error").count() == 1, "a failure toast stays")
    page.locator(".toast.error").get_by_role("button", name="Close").click()
    check(page.locator(".toast.error").count() == 0, "a failure toast closes")

    # dark theme and a phone-sized window
    page.get_by_role("button", name=re.compile("^Theme")).click()
    page.get_by_role("button", name=re.compile("^Theme")).click()
    check(page.evaluate("() => document.documentElement.dataset.theme") == "dark", "the theme button switches to dark")
    page.goto(base + "/documents")
    page.wait_for_selector("tr:has-text('renamed in the browser')", timeout=15000)
    shot("documents-dark")
    page.set_viewport_size({"width": 390, "height": 780})
    page.wait_for_timeout(300)
    check(page.evaluate("() => document.documentElement.scrollWidth <= window.innerWidth"), "the page fits a phone screen without sideways scrolling")
    shot("documents-phone")
    check(page.locator(".bottom-places").is_visible() and page.locator(".bottom-places a").all_inner_texts() == ["Tablet", "Documents", "Connections", "Settings"] and not page.locator(".places").is_visible(),
          "on a phone the four places move to a bar at the bottom")
    page.locator(".bottom-places").get_by_role("link", name="Settings").click()
    page.wait_for_url("**/settings", timeout=5000)
    check(page.locator(".bottom-places a.on").inner_text() == "Settings", "the bottom bar opens a place and marks it")
    shot("menu-phone")
    page.set_viewport_size({"width": 1280, "height": 720})

    page.goto(base + "/some/deep/link")
    page.wait_for_timeout(500)
    check(page.evaluate("() => !!document.querySelector('#root')"), "deep links are served the app")

    # the static files come with the right types; pdf.js's worker is bundled under /assets/ (checked with the reader)
    for path, ctype in (("/favicon.ico", "image/"), ("/robots.txt", "text/plain")):
        r = page.request.get(base + path)
        check(r.status == 200 and ctype in r.headers.get("content-type", ""), "%s is served as %s" % (path, ctype))

    # renaming your own account: signed out, the new name signs in, the paired device followed
    page.goto(base + "/admin")
    page.wait_for_selector("tr:has-text('test')", timeout=15000)
    row_action("test", "Edit")
    page.locator("dialog input[name=userid]").fill("owner")
    page.locator("dialog").get_by_role("button", name="Save changes").click()
    page.locator("dialog").get_by_role("button", name="Rename and sign out").click()
    # the dialog has a password field too: wait for the sign-in form itself
    page.wait_for_selector(".login form", timeout=15000)
    check(True, "renaming your own account signs you out")
    page.locator("input").first.fill("test")
    page.locator("input[type=password]").fill("testpass")
    page.locator("button[type=submit]").click()
    page.wait_for_selector("[role=alert]", timeout=15000)
    page.locator("input").first.fill("owner")
    page.locator("input[type=password]").fill("testpass")
    page.locator("button[type=submit]").click()
    page.wait_for_selector("tr:has-text('owner')", timeout=15000)
    page.goto(base + "/documents")
    page.wait_for_selector("tr:has-text('renamed in the browser')", timeout=15000)
    check(True, "the new name signs in and the documents are there; the old name does not")
    page.goto(base + "/devices")
    page.locator("button.device-row").first.wait_for(timeout=15000)
    check(page.locator("button.device-row", has_text="Work laptop").count() == 1, "paired devices follow the renamed account")

    # refused on purpose above: a local folder from the web ui, a wrong Obsidian setup URI, a wrong Paprika password,
    # a tablet link to a public address and to an address where nothing answers, the stand-in answer to the confirmed
    # password (a 400, so nothing links), an action on a tablet that is not
    # linked and an action the link does not have, Sync now on a tablet that is asleep, the updates switch on a
    # tablet that does not answer, an upload over a document of that name (409), the replace whose copy is made to
    # fail (500) and the Unpair made to fail (500)
    linked = "/ui/api/tablets/"
    upload = base + "/ui/api/documents/upload"
    unexpected = [b for b in bad if b not in ("409 " + upload, "500 " + upload) and "/ui/api/screenshare" not in b and "/ui/api/login" not in b and "403 " + base + "/ui/api/integrations" not in b and "400 " + base + "/ui/api/obsidian/connect" not in b and "400 " + base + "/ui/api/paprika/connect" not in b
                  and not (b.startswith(("400 ", "502 ")) and linked in b and b.endswith(("/probe", "/relink", "/tailscale", "/link")))
                  and not (b.startswith("404 ") and linked in b and "/actions/" in b)
                  and not (b.startswith("409 ") and "/ui/api/devices/" in b and b.endswith("/sync"))
                  and not (b.startswith("500 ") and "/ui/api/devices/" in b and b.count("/") == base.count("/") + 4)
                  and not (b.startswith("502 ") and linked in b and "/actions/updates-" in b)]
    check(not unexpected, "no failed requests: %s" % unexpected[:5])
    errors = [e for e in errors if "status of 403" not in e and "status of 401" not in e and "status of 400" not in e and "status of 502" not in e and "status of 404" not in e
              and "status of 409" not in e and "status of 500" not in e]
    check(not errors, "no script errors: %s" % errors[:5])
    browser.close()

sys.exit(1 if problems else 0)
