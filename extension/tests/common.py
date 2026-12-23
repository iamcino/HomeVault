"""What the tests in both browsers need: a site to log in to, and a server."""

import http.server
import os
import pathlib
import socket
import subprocess
import threading
import time
import urllib.request

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
SERVER = os.environ.get("HOME_VAULT_SERVER", ROOT / "target" / "debug" / "vault-server")
MASTER = "correct horse battery"


class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        page = (HERE / "site.html").read_bytes()
        if self.path.startswith("/welcome"):
            page = b"<!doctype html><title>Welcome</title><h1>Welcome</h1>"
        self.send_response(200)
        self.send_header("content-type", "text/html; charset=utf-8")
        # As strict as sites get about what others add to them.
        if self.path.startswith("/strict"):
            self.send_header("content-security-policy", "default-src 'none'; script-src 'unsafe-inline'; form-action 'self'")
        self.end_headers()
        self.wfile.write(page)

    def log_message(self, *_):
        pass


def free_port():
    with socket.socket() as one:
        one.bind(("127.0.0.1", 0))
        return one.getsockname()[1]


def serve_site():
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return f"http://localhost:{server.server_port}"


def serve_vault(folder):
    port = free_port()
    env = {**os.environ, "HOME_VAULT_DATA": f"{folder}/data", "HOME_VAULT_ADDR": f"127.0.0.1:{port}"}
    running = subprocess.Popen([SERVER], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    url = f"http://127.0.0.1:{port}"
    for _ in range(100):
        try:
            urllib.request.urlopen(f"{url}/api/health")
            break
        except OSError:
            time.sleep(0.1)
    invite = subprocess.run([SERVER, "invite"], env=env, check=True, capture_output=True, text=True)
    return running, url, invite.stdout.strip()
