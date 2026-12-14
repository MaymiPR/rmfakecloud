#!/usr/bin/env python3
"""A stand-in for Paprika's cloud sync, for the end-to-end check: it signs one account in, serves a pantry and a
grocery list, and takes uploads. The server is pointed at it with RM_PAPRIKA_API (see run.sh).

    fake_paprika.py PORT

Uses only the standard library (http.server): https://docs.python.org/3/library/http.server.html
"""
import json
import sys
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

EMAIL, PASSWORD, SESSION = "cook@example.com", "CHANGE_ME_e2e_only", "e2e-session"
LISTS = {
    "/api/v2/sync/status/": {"groceries": 1, "grocerylists": 1, "groceryaisles": 1, "pantry": 1},
    "/api/v2/sync/grocerylists/": [{"uid": "L1", "name": "Groceries", "is_default": True, "order_flag": 0}],
    "/api/v2/sync/groceryaisles/": [{"uid": "A1", "name": "Produce", "order_flag": 1}],
    "/api/v2/sync/groceryingredients/": [],
    "/api/v2/sync/groceries/": [
        {"uid": "G1", "name": "Apples", "ingredient": "apples", "list_uid": "L1", "aisle": "Produce", "aisle_uid": "A1", "purchased": False},
        {"uid": "G2", "name": "Milk", "ingredient": "milk", "list_uid": "L1", "aisle": "", "aisle_uid": None, "purchased": True},
    ],
    "/api/v3/sync/pantry/": [
        {"uid": "P1", "ingredient": "Butter", "quantity": "2 sticks", "aisle": "", "aisle_uid": None, "in_stock": True},
        {"uid": "P2", "ingredient": "Rice", "quantity": "", "aisle": "", "aisle_uid": None, "in_stock": False},
    ],
}


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def reply(self, status, payload):
        data = json.dumps(payload).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def signed_in(self):
        return self.headers.get("Authorization") == "Bearer " + SESSION

    def do_GET(self):
        if not self.signed_in():
            return self.reply(401, {"error": "sign in"})
        if self.path not in LISTS:
            return self.reply(404, {"error": "no such address"})
        self.reply(200, {"result": LISTS[self.path]})

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if self.path == "/api/v1/account/login/":
            form = urllib.parse.parse_qs(body.decode())
            if form.get("email") == [EMAIL] and form.get("password") == [PASSWORD]:
                return self.reply(200, {"result": {"token": SESSION}})
            return self.reply(403, {"error": {"code": 0, "message": "Invalid or missing credentials"}})
        if not self.signed_in():
            return self.reply(401, {"error": "sign in"})
        self.reply(200, {"result": True})   # an upload, or the call that tells the apps to sync


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
