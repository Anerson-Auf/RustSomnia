"""Loopback peer for the Windows test. Accept only the disposable fixture identity."""
import base64
import os
from pathlib import Path
import secrets
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer

import spnego


class Fixture(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    timeout = 5
    context = None

    def log_message(self, *args):
        pass

    def reply(self, status, body=b"", challenge=None):
        self.send_response(status)
        if challenge:
            self.send_header("WWW-Authenticate", challenge)
            self.send_header("Set-Cookie", "fixture=discard")
        if status == 302:
            self.send_header("Location", "/unexpected")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        size = int(self.headers.get("Content-Length", "0"))
        data = self.rfile.read(size)
        if self.path not in ("/check", "/redirect", "/orders?q=a%20b"):
            return self.reply(404)
        if "Cookie" in self.headers or "Proxy-Authorization" in self.headers:
            return self.reply(400)
        auth = self.headers.get("Authorization", "")
        if not auth:
            return self.reply(401, challenge="NTLM")
        if not auth.startswith("NTLM "):
            return self.reply(400)

        if self.context is None:
            self.context = spnego.server(
                hostname="localhost",
                service="HTTP",
                protocol="ntlm",
                context_req=spnego.ContextReq.none,
                options=spnego.NegotiateOptions.use_ntlm,
            )
        try:
            token = self.context.step(base64.b64decode(auth[5:], validate=True))
        except spnego.exceptions.SpnegoError:
            self.context = None
            self.server.rejected += 1
            return self.reply(401, b"denied", "NTLM")
        if not self.context.complete:
            return self.reply(401, challenge="NTLM " + base64.b64encode(token).decode("ascii"))

        if self.context.client_principal != r"EXAMPLE\fixture":
            return self.reply(403)
        self.context = None
        self.server.accepted += 1
        if self.path == "/redirect":
            return self.reply(302, b"stay")
        if self.path == "/orders?q=a%20b":
            if self.command != "POST" or data != b'{"one":1}':
                return self.reply(400)
            if self.headers.get_content_type() != "application/json":
                return self.reply(415)
            return self.reply(201, b"saved")
        self.reply(200, b"verified")

    do_POST = do_GET


with tempfile.TemporaryDirectory() as root:
    password = secrets.token_urlsafe(24)
    store = Path(root) / "fixture"
    store.write_text(f"EXAMPLE:fixture:{password}\n", encoding="utf-8")
    os.environ["NTLM_USER_FILE"] = str(store)
    with HTTPServer(("127.0.0.1", 0), Fixture) as server:
        server.accepted = server.rejected = 0
        thread = threading.Thread(target=server.serve_forever, args=(0.05,), daemon=True)
        thread.start()
        # This private pipe goes to the test process. No HTTP headers are logged.
        print(server.server_port, password, flush=True)
        sys.stdin.buffer.read(1)
        server.shutdown()
        thread.join()
        print(server.accepted, server.rejected, flush=True)
