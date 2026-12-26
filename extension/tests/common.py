"""What the tests in both browsers need: a site to log in to, and a server."""

import base64
import email
import email.header
import hmac
import http.server
import os
import pathlib
import queue
import re
import socket
import socketserver
import subprocess
import threading
import time
import urllib.request

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
SERVER = os.environ.get("HOME_VAULT_SERVER", ROOT / "target" / "debug" / "vault-server")
HV = os.environ.get("HOME_VAULT_HV", ROOT / "target" / "debug" / "hv")
MASTER = "correct horse battery"


LOGO = b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 20"><rect width="40" height="20" fill="#c33"/></svg>'


class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        page = (HERE / "site.html").read_bytes()
        if self.path.startswith("/welcome"):
            page = b"<!doctype html><title>Welcome</title><h1>Welcome</h1>"
        kind = "text/html; charset=utf-8"
        if self.path == "/logo.svg":
            page, kind = LOGO, "image/svg+xml"
        self.send_response(200)
        self.send_header("content-type", kind)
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


class Mail(socketserver.StreamRequestHandler):
    """Just enough of a mail server to see what was sent."""

    def handle(self):
        say = lambda line: self.wfile.write(line + b"\r\n")
        say(b"220 here")
        while line := self.rfile.readline().strip():
            if line.upper() == b"DATA":
                say(b"354 go on")
                lines = []
                while (line := self.rfile.readline().rstrip(b"\r\n")) != b".":
                    lines.append(line)
                self.server.letters.put(email.message_from_bytes(b"\n".join(lines)))
            say(b"250 ok")


def serve_mail():
    server = socketserver.ThreadingTCPServer(("127.0.0.1", 0), Mail)
    server.daemon_threads = True
    server.letters = queue.Queue()
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def security_key(page):
    """A device with passkeys that this page can use. It asks for a PIN."""
    devtools = page.context.new_cdp_session(page)
    devtools.send("WebAuthn.enable")
    options = {"protocol": "ctap2", "ctap2Version": "ctap2_1", "transport": "internal", "hasResidentKey": True, "hasPrf": True}
    options |= {"isUserVerified": True, "hasUserVerification": True, "automaticPresenceSimulation": True}
    made = devtools.send("WebAuthn.addVirtualAuthenticator", {"options": options})
    return devtools, made["authenticatorId"]


def code_from(letters, about):
    """The code in the next letter with these words in its subject."""
    while True:
        letter = letters.get(timeout=20)
        if about in str(email.header.make_header(email.header.decode_header(letter["Subject"]))):
            body = letter.get_payload(decode=True).decode()
            return next(line for line in body.splitlines() if re.fullmatch(r"[\w-]{20,}|\d{6}", line))


def totp(secret, steps=0):
    """The code for now, or for some steps of 30 seconds later."""
    # One that is about to run out would be too old when it is sent.
    left = 30 - time.time() % 30
    if steps < 0 and left < 8:
        time.sleep(left)
    key = base64.b32decode(secret + "=" * (-len(secret) % 8))
    mac = hmac.digest(key, (int(time.time()) // 30 + steps).to_bytes(8, "big"), "sha1")
    at = mac[-1] & 15
    return f"{(int.from_bytes(mac[at:at + 4], 'big') & 0x7FFFFFFF) % 10**6:06}"


def serve_vault(folder, mail):
    port = free_port()
    env = {**os.environ, "HOME_VAULT_DATA": f"{folder}/data", "HOME_VAULT_ADDR": f"127.0.0.1:{port}"}
    env |= {"HOME_VAULT_SMTP": f"smtp://127.0.0.1:{mail.server_address[1]}", "HOME_VAULT_MAIL_FROM": "vault@example.com", "HOME_VAULT_MAIL_LANG": "en"}
    running = subprocess.Popen([SERVER], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    # Passkeys belong to a name, not to a number.
    url = f"http://localhost:{port}"
    for _ in range(100):
        try:
            urllib.request.urlopen(f"{url}/api/health")
            break
        except OSError:
            time.sleep(0.1)
    invite = subprocess.run([SERVER, "invite"], env=env, check=True, capture_output=True, text=True)
    return running, url, invite.stdout.strip()
