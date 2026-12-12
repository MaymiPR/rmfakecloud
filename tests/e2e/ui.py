#!/usr/bin/env python3
"""Drives the real web ui in headless Chrome against a running server.

    ui.py http://localhost:3931 [screenshot-dir]

Expects the admin account test / testpass (first login on an empty data directory creates it)
and a document named "paper" uploaded beforehand (see run.sh). Needs `pip install playwright`
and a Chrome/Chromium on the machine.
"""
import sys
from playwright.sync_api import sync_playwright

base = sys.argv[1].rstrip("/")
shots = sys.argv[2] if len(sys.argv) > 2 else None
problems = []


def check(cond, what):
    print(("ok   " if cond else "FAIL ") + what)
    if not cond:
        problems.append(what)


with sync_playwright() as p:
    browser = p.chromium.launch(channel="chrome", headless=True, args=["--no-sandbox"])
    page = browser.new_page()
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    bad = []
    page.on("response", lambda r: bad.append("%d %s" % (r.status, r.url)) if r.status >= 400 else None)

    page.goto(base + "/")
    page.wait_for_selector("input[type=password]", timeout=15000)
    check(True, "unauthenticated visit lands on the login form")
    page.locator("input").first.fill("test")
    page.locator("input[type=password]").fill("testpass")
    page.locator("button[type=submit]").click()
    page.wait_for_function("() => !document.querySelector('input[type=password]')", timeout=15000)
    check(page.evaluate("() => !!localStorage.getItem('authToken')"), "login stores the session")
    if shots:
        page.screenshot(path=shots + "/home.png")

    page.goto(base + "/documents")
    page.wait_for_selector("text=paper", timeout=15000)
    check(True, "document list shows the uploaded document")
    check(page.locator("text=Books").count() > 0, "document list shows the folder")
    if shots:
        page.screenshot(path=shots + "/documents.png")

    page.goto(base + "/connect")
    page.wait_for_timeout(1500)
    body = page.inner_text("body")
    import re
    check(bool(re.search(r"\b[a-z]{8}\b", body)), "connect page shows a pairing code")

    page.goto(base + "/admin")
    page.wait_for_selector("text=test", timeout=15000)
    check(True, "admin page lists the user")

    # rename through the dialog, then archive and restore, all with the buttons a person uses
    page.goto(base + "/documents")
    page.wait_for_selector("text=paper", timeout=15000)
    row = page.locator(".filelist-item", has_text="paper").first
    row.locator("input[type=checkbox]").click()
    page.get_by_role("button", name="Rename").click()
    box = page.locator(".modal input[type=text]")
    box.fill("renamed in the browser")
    box.press("Enter")
    page.wait_for_selector("text=renamed in the browser", timeout=15000)
    check(True, "rename dialog renames the document")

    page.on("dialog", lambda d: d.accept())
    row = page.locator(".filelist-item", has_text="renamed in the browser").first
    row.locator("input[type=checkbox]").click()
    page.get_by_role("button", name="Archive").click()
    page.wait_for_function("() => !document.body.innerText.includes('renamed in the browser')", timeout=15000)
    check(True, "archive removes it from the list")
    page.goto(base + "/archive")
    page.wait_for_selector("text=renamed in the browser", timeout=15000)
    if shots:
        page.screenshot(path=shots + "/archive.png")
    page.get_by_role("button", name="Restore").click()
    page.wait_for_selector("text=Nothing archived", timeout=15000)
    check(True, "archive page lists it and restores it")
    page.goto(base + "/documents")
    page.wait_for_selector("text=renamed in the browser", timeout=15000)
    check(True, "the restored document is back in the list")

    # a change made elsewhere shows up without reloading the page
    page.evaluate("""async () => {
        const fd = new FormData();
        fd.append('parent', 'root');
        fd.append('file', new File(['%PDF-1.4 live'], 'pushed-live.pdf', {type: 'application/pdf'}));
        await fetch('/ui/api/documents/upload', {method: 'POST', body: fd});
    }""")
    page.wait_for_selector("text=pushed-live", timeout=15000)
    check(True, "the list updates live when something changes on the server")

    page.goto(base + "/activity")
    page.wait_for_selector("text=Archived \"renamed in the browser\"", timeout=15000)
    check(True, "activity page shows the history")
    page.get_by_role("tab", name="Devices").click()
    page.get_by_role("button", name="Unpair").first.wait_for(timeout=15000)
    check(True, "devices tab lists the paired client")
    if shots:
        page.screenshot(path=shots + "/activity.png")

    page.goto(base + "/admin")
    page.wait_for_selector("text=Make admin", timeout=15000)
    page.get_by_role("button", name="Show").click()
    page.wait_for_selector("pre", timeout=15000)
    check("level=" in page.inner_text("pre"), "admin page shows the server log")

    page.goto(base + "/integrations")
    page.wait_for_timeout(1000)
    page.goto(base + "/some/deep/link")
    page.wait_for_timeout(500)
    check(page.evaluate("() => !!document.querySelector('#root')"), "deep links are served the app")

    # the bundle, worker and static files come with the right types
    for path, ctype in (("/favicon.ico", "image/"), ("/robots.txt", "text/plain"), ("/pdf.worker.js", "javascript")):
        r = page.request.get(base + path)
        check(r.status == 200 and ctype in r.headers.get("content-type", ""), "%s is served as %s" % (path, ctype))

    unexpected = [b for b in bad if "/ui/api/screenshare" not in b]
    check(not unexpected, "no failed requests: %s" % unexpected[:5])
    check(not errors, "no script errors: %s" % errors[:5])
    browser.close()

sys.exit(1 if problems else 0)
