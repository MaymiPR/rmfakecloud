#!/usr/bin/env python3
"""Checks the features added on top of the original server, over the http api, as two users.

    features.py http://localhost:3931

Expects the admin `test` / `testpass` to exist. Standard library only.
"""
import gzip, http.client, io, json, sys, threading, time, urllib.parse, zipfile

base = urllib.parse.urlparse(sys.argv[1])
problems = []
PDF = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF\n"


def check(cond, what):
    print(("ok   " if cond else "FAIL ") + what)
    if not cond:
        problems.append(what)


def call(method, path, token=None, body=None, headers=None):
    c = http.client.HTTPConnection(base.hostname, base.port, timeout=30)
    h = dict(headers or {})
    if token:
        h["Authorization"] = "Bearer " + token
    if isinstance(body, (dict, list)):
        body = json.dumps(body)
        h["Content-Type"] = "application/json"
    c.request(method, path, body=body, headers=h)
    r = c.getresponse()
    data = r.read()
    c.close()
    try:
        parsed = json.loads(data)
    except ValueError:
        parsed = data
    return r.status, parsed, {k.lower(): v for k, v in r.getheaders()}


def login(user, pw):
    st, _, _ = call("POST", "/ui/api/login", body={"email": user, "password": pw})
    c = http.client.HTTPConnection(base.hostname, base.port, timeout=30)
    c.request("POST", "/ui/api/login", body=json.dumps({"email": user, "password": pw}), headers={"Content-Type": "application/json"})
    r = c.getresponse()
    tok = r.read().decode()
    c.close()
    return tok if r.status == 200 else None


def upload(token, name, data=PDF, parent="root"):
    b = "----feat"
    body = ("--%s\r\nContent-Disposition: form-data; name=\"parent\"\r\n\r\n%s\r\n--%s\r\nContent-Disposition: form-data; name=\"file\"; filename=\"%s\"\r\nContent-Type: application/pdf\r\n\r\n" % (b, parent, b, name)).encode() + data + ("\r\n--%s--\r\n" % b).encode()
    st, docs, _ = call("POST", "/ui/api/documents/upload", token, body, {"Content-Type": "multipart/form-data; boundary=" + b})
    return docs[0]["ID"] if st == 200 else None


def names(tree, key="Entries"):
    out = {}

    def walk(entries, path):
        for e in entries or []:
            out[e["id"]] = path + e["name"]
            if e.get("isFolder"):
                walk(e.get("children"), path + e["name"] + "/")

    walk(tree[key], "")
    return out


admin = login("test", "testpass")
check(bool(admin), "admin signs in")

# ---- a second user, and the admin role switch
st, _, _ = call("POST", "/ui/api/users", admin, {"userid": "friend", "email": "friend@example.com", "newpassword": "friendpass"})
check(st in (201, 400), "second user exists")
friend = login("friend", "friendpass")
check(bool(friend), "second user signs in")
check(call("GET", "/ui/api/users", friend)[0] == 403, "a normal user can not list users")
check(call("PUT", "/ui/api/users", admin, {"userid": "friend", "isAdmin": True})[0] == 202, "admin role is granted")
check(call("GET", "/ui/api/users", login("friend", "friendpass"))[0] == 200, "the new admin can list users after signing in again")
check(call("PUT", "/ui/api/users", admin, {"userid": "friend", "isAdmin": False})[0] == 202, "admin role is removed")
check(call("PUT", "/ui/api/users", admin, {"userid": "test", "isAdmin": False})[0] == 400, "an admin can not demote themselves")
friend = login("friend", "friendpass")

# ---- live events: listen while things happen
events = []


def listen():
    c = http.client.HTTPConnection(base.hostname, base.port, timeout=20)
    c.request("GET", "/ui/api/events/stream", headers={"Authorization": "Bearer " + admin, "Accept": "text/event-stream"})
    r = c.getresponse()
    events.append(("content-type", r.getheader("content-type")))
    try:
        while True:
            line = r.fp.readline()
            if not line:
                break
            if line.startswith(b"data:"):
                events.append(json.loads(line[5:]))
    except Exception:
        pass


threading.Thread(target=listen, daemon=True).start()
time.sleep(0.5)

# ---- rename, move
doc = upload(admin, "Report.pdf")
check(bool(doc), "upload")
st, folder, _ = call("POST", "/ui/api/folders", admin, {"name": "Work", "parentId": ""})
st, sub, _ = call("POST", "/ui/api/folders", admin, {"name": "Inner", "parentId": folder["ID"]})
check(call("PATCH", "/ui/api/documents/" + doc, admin, {"name": "Annual Report"})[0] == 200, "rename")
check(call("PATCH", "/ui/api/documents/%s/parent" % doc, admin, {"parent": sub["ID"]})[0] == 200, "move into a subfolder")
tree = call("GET", "/ui/api/documents", admin)[1]
check(names(tree).get(doc) == "Work/Inner/Annual Report", "the tree shows the new name and place: %s" % names(tree).get(doc))
check(call("PATCH", "/ui/api/documents/%s/parent" % folder["ID"], admin, {"parent": sub["ID"]})[0] == 400, "a folder can not be moved into its own subfolder")
check(call("PATCH", "/ui/api/documents/%s/parent" % doc, admin, {"parent": "no-such-folder"})[0] == 400, "moving into a missing folder is refused")
check(call("PATCH", "/ui/api/documents/" + doc, admin, {"name": "  "})[0] == 400, "an empty name is refused")
check(call("PATCH", "/ui/api/documents/nope", admin, {"name": "x"})[0] == 404, "renaming an unknown document is 404")
check(call("PATCH", "/ui/api/documents/" + doc, friend, {"name": "hijack"})[0] == 404, "another user can not rename it")

# ---- archive and restore
check(call("POST", "/ui/api/documents/%s/archive" % folder["ID"], admin)[0] == 400, "folders are not archived")
check(call("POST", "/ui/api/documents/%s/archive" % doc, admin)[0] == 200, "archive")
tree = call("GET", "/ui/api/documents", admin)[1]
check(doc not in names(tree), "an archived document leaves the synced account")
arch = call("GET", "/ui/api/archive", admin)[1]
check(len(arch) == 1 and arch[0]["name"] == "Annual Report" and arch[0]["type"] == "pdf", "it is listed in the archive")
check(call("GET", "/ui/api/archive", friend)[1] == [], "the archive is per user")
check(call("POST", "/ui/api/archive/%s/restore" % doc, friend)[0] == 400, "another user can not restore it")
check(call("POST", "/ui/api/archive/%s/restore" % doc, admin)[0] == 200, "restore")
tree = call("GET", "/ui/api/documents", admin)[1]
check(names(tree).get(doc) == "Work/Inner/Annual Report", "restored where it was")
check(call("GET", "/ui/api/archive", admin)[1] == [], "the archive is empty again")
st, data, _ = call("GET", "/ui/api/documents/" + doc, admin)
check(st == 200 and data == PDF, "the restored document has its content")
doc2 = upload(admin, "Old.pdf")
call("POST", "/ui/api/documents/%s/archive" % doc2, admin)
check(call("DELETE", "/ui/api/archive/" + doc2, admin)[0] == 200 and call("GET", "/ui/api/archive", admin)[1] == [], "an archived document can be deleted for good")

# ---- sharing
check(call("GET", "/ui/api/sharetargets", admin)[1] == ["friend"], "share targets are the other users")
check(call("POST", "/ui/api/documents/%s/share" % doc, admin, {"userid": "friend"})[0] == 200, "share")
check(call("POST", "/ui/api/documents/%s/share" % doc, admin, {"userid": "test"})[0] == 400, "sharing with yourself is refused")
check(call("POST", "/ui/api/documents/%s/share" % doc, admin, {"userid": "nobody"})[0] == 400, "sharing with an unknown user is refused")
check(call("POST", "/ui/api/documents/%s/share" % doc, friend, {"userid": "test"})[0] == 400, "a user can not share a document they do not own")
theirs = call("GET", "/ui/api/documents", friend)[1]
got = [i for i, n in names(theirs).items() if n == "Annual Report"]
check(len(got) == 1 and got[0] != doc, "the other user has their own copy at the top level")
st, data, _ = call("GET", "/ui/api/documents/" + got[0], friend)
check(st == 200 and data == PDF, "the copy has the content")
call("DELETE", "/ui/api/documents/" + got[0], friend)
check(doc in names(call("GET", "/ui/api/documents", admin)[1]), "deleting the copy leaves the original")
sh = call("GET", "/ui/api/shares", friend)[1]
check(len(sh) == 1 and sh[0]["from"] == "test" and sh[0]["to"] == "friend", "both sides see the share in their history")

# ---- devices
code = call("GET", "/ui/api/newcode", admin)[1]
st, dev, _ = call("POST", "/token/json/2/device/new", body={"code": code, "deviceDesc": "remarkable", "deviceID": "tablet-1"})
dev = dev.decode()
check(call("POST", "/token/json/2/user/new", dev)[0] == 200, "a paired device gets a user token")
devs = call("GET", "/ui/api/devices", admin)[1]
mine = [d for d in devs if d["id"] == "tablet-1"]
check(len(mine) == 1 and mine[0]["pairedAt"] and mine[0]["description"] == "remarkable", "the device is listed")
check(call("GET", "/ui/api/devices", friend)[1] == [], "devices are per user")
check(call("DELETE", "/ui/api/devices/tablet-1", admin)[0] == 200, "unpair from the web")
check(call("POST", "/token/json/2/user/new", dev)[0] == 401, "the unpaired device's token no longer works")
check(all(d["id"] != "tablet-1" for d in call("GET", "/ui/api/devices", admin)[1]), "the device is gone from the list")

# ---- history, log, compression
time.sleep(0.5)
kinds = [e["kind"] for e in events if isinstance(e, dict)]
check(events and events[0] == ("content-type", "text/event-stream"), "the event stream is server-sent events")
for k in ("doc.uploaded", "folder.created", "doc.changed", "doc.archived", "doc.restored", "doc.shared", "device.paired", "device.unpaired"):
    check(k in kinds, "live event %s arrived" % k)
check("doc.received" not in kinds, "events of other users are not delivered")
hist = call("GET", "/ui/api/events", admin)[1]
check(hist[0]["kind"] == "device.unpaired" and any(e["kind"] == "doc.shared" and e["data"]["to"] == "friend" for e in hist), "the activity history is stored, newest first")
check(any(e["kind"] == "doc.received" for e in call("GET", "/ui/api/events", friend)[1]), "the receiver has the share in their history")
check(call("GET", "/ui/api/emails", admin)[1] == [], "email history is empty without sent mail")
st, log, _ = call("GET", "/ui/api/admin/logs", admin)
check(st == 200 and any("level=" in l for l in log), "admins can read the server log")
check(call("GET", "/ui/api/admin/logs", friend)[0] == 403, "normal users can not")
c = http.client.HTTPConnection(base.hostname, base.port, timeout=30)
c.request("GET", "/ui/api/events", headers={"Authorization": "Bearer " + admin, "Accept-Encoding": "gzip"})
r = c.getresponse()
raw = r.read()
check(r.getheader("content-encoding") == "gzip" and json.loads(gzip.decompress(raw))[0]["kind"], "json is gzip compressed on request")
c.request("GET", "/ui/api/documents/" + doc, headers={"Authorization": "Bearer " + admin, "Accept-Encoding": "gzip"})
r = c.getresponse()
check(r.getheader("content-encoding") is None and r.read() == PDF, "document downloads are not re-encoded")
for path in ("/ui/api/events", "/ui/api/archive", "/ui/api/devices", "/ui/api/emails", "/ui/api/shares", "/ui/api/events/stream", "/ui/api/sharetargets"):
    if call("GET", path)[0] != 401:
        check(False, "%s needs a login" % path)
check(True, "the new endpoints all need a login")

# cleanup so the other checks see the account they expect
call("DELETE", "/ui/api/documents/" + doc, admin)
call("DELETE", "/ui/api/documents/" + sub["ID"], admin)
call("DELETE", "/ui/api/documents/" + folder["ID"], admin)
sys.exit(1 if problems else 0)
