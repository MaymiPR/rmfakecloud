# The browser, the page and the helpers every area uses.
# Run by ui.py in one namespace with the other areas, in its order: what an area before this one set up is here.

# Chrome as in CI; E2E_BROWSER names another Chromium channel where Chrome is not installed (msedge on Windows)
browser = p.chromium.launch(channel=os.environ.get("E2E_BROWSER", "chrome"), headless=True, args=["--no-sandbox"])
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
    # a row of a table, or of My files and the trash, which are kit rows
    return page.locator("tr, .doc-row", has_text=name).first

def kind(name):
    # the kinds are a dropdown; one that needs setup first says so after its name
    page.locator("dialog button[name=provider]").click()
    page.locator("dialog [role=listbox] [role=option]").filter(has_text=re.compile("^" + re.escape(name) + r"( \(needs setup\))?$")).click()

def row_action(name, action):
    row(name).get_by_role("button", name="Actions for " + name).click()
    page.get_by_role("menuitem", name=action, exact=True).click()
