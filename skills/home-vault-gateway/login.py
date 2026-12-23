#!/usr/bin/env python3
"""Logs in to a website with an item from Home Vault, in a browser on this machine.

The user name, password and one-time code go from the owner's gateway straight
into the page. They are never printed, logged or written to a file, so the agent
that runs this never sees them. The last line of output is JSON that says how it
went.

Needs: pip install playwright && playwright install chromium

    HOME_VAULT_GATEWAY   https://<machine>.<tailnet>.ts.net
    HOME_VAULT_TOKEN     the agent's token, or the stand-in that its platform
                         replaces with the token on the way out
    HOME_VAULT_PROXY     a proxy for the gateway only, if it needs one
"""

import argparse
import base64
import json
import os
import re
import select
import socket
import socketserver
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid
from pathlib import Path
from urllib.parse import unquote, urlsplit

PASSWORD = 'input[type="password"]'
USERNAME = ", ".join(
    [
        'input[autocomplete~="username"]',
        'input[type="email"]',
        'input[name*="user" i]:not([type="hidden"])',
        'input[id*="user" i]:not([type="hidden"])',
        'input[name*="login" i]:not([type="hidden"]):not([type="submit"])',
        'input[name*="email" i]:not([type="hidden"])',
    ]
)
CODE = ", ".join(
    ['input[autocomplete="one-time-code"]']
    + [
        f'input[{attribute}*="{word}" i]:not([type="hidden"]):not([type="submit"])'
        for attribute in ("name", "id")
        for word in ("otp", "totp", "2fa", "mfa", "twofactor", "two_factor")
    ]
    + ['input[name="code" i]', 'input[inputmode="numeric"][maxlength="6"]']
)


class Stop(Exception):
    """Ends the run. The text is shown, so it must never hold a secret."""

    def __init__(self, status, reason):
        super().__init__(reason)
        self.status = status


# --- the gateway -----------------------------------------------------------


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *_):
        return None


class Gateway:
    def __init__(self):
        try:
            self.url = os.environ["HOME_VAULT_GATEWAY"].rstrip("/")
            self.token = os.environ["HOME_VAULT_TOKEN"]
        except KeyError as missing:
            raise Stop("failed", f"{missing.args[0]} is not set") from None
        handlers = [NoRedirect]
        if proxy := os.environ.get("HOME_VAULT_PROXY"):
            handlers.append(urllib.request.ProxyHandler({"http": proxy, "https": proxy}))
            # Or the gateway may count as an address that needs no proxy.
            os.environ.pop("no_proxy", None)
            os.environ.pop("NO_PROXY", None)
        self.opener = urllib.request.build_opener(*handlers)

    def post(self, path, body):
        headers = {
            "Authorization": f"Bearer {self.token}",
            "Content-Type": "application/json",
        }
        data = json.dumps(body).encode()
        request = urllib.request.Request(self.url + path, data, headers)
        try:
            with self.opener.open(request, timeout=60) as response:
                answer = json.load(response)
        except urllib.error.HTTPError as error:
            why = "the token is wrong" if error.code == 401 else f"HTTP {error.code}"
            raise Stop("failed", f"the gateway refused: {why}") from None
        except (OSError, ValueError) as error:
            name = type(error).__name__
            raise Stop("failed", f"no answer from the gateway ({name})") from None
        if answer["status"] in ("done", "pending"):
            return answer
        raise Stop(answer["status"], answer["reason"])

    def login(self, item, url, purpose):
        """Waits for the owner if it has to."""
        body = {"item": item, "url": url, "purpose": purpose}
        body["request_id"] = str(uuid.uuid4())
        told = False
        while (answer := self.post("/login", body))["status"] == "pending":
            if not told and answer["waiting_for"] == "owner":
                say("waiting for the owner, who runs: hv approve")
                told = True
            time.sleep(3)
        return answer

    def code(self, item, url):
        return self.post("/login/code", {"item": item, "url": url})["code"]


# --- the browser -----------------------------------------------------------


def is_open(port):
    with socket.socket() as probe:
        probe.settimeout(1)
        return probe.connect_ex(("127.0.0.1", port)) == 0


def wait_until_open(port, what):
    for _ in range(150):
        if is_open(port):
            return
        time.sleep(0.2)
    raise Stop("failed", f"{what} did not start")


def start_browser(program, port, profile):
    """Starts a browser that stays open, so that the agent can go on in it."""
    profile.mkdir(mode=0o700, parents=True, exist_ok=True)
    command = [
        program,
        "--headless=new",
        f"--remote-debugging-port={port}",
        f"--user-data-dir={profile}",
        "--window-size=1280,900",
        "--no-first-run",
        "--disable-save-password-bubble",
    ]
    if hasattr(os, "geteuid") and os.geteuid() == 0:
        # Chromium does not start as root otherwise.
        command.append("--no-sandbox")
    proxy = os.environ.get("HTTPS_PROXY") or os.environ.get("https_proxy")
    if proxy:
        if urlsplit(proxy).username:
            # Chromium cannot log in to a proxy by itself.
            detach([sys.executable, os.path.abspath(__file__), "--relay", str(port + 1)])
            wait_until_open(port + 1, "the proxy relay")
            proxy = f"http://127.0.0.1:{port + 1}"
        command.append(f"--proxy-server={proxy}")
    detach(command + ["about:blank"])
    wait_until_open(port, "the browser")


def detach(command):
    quiet = subprocess.DEVNULL
    subprocess.Popen(
        command, stdin=quiet, stdout=quiet, stderr=quiet, start_new_session=True
    )


class Relay(socketserver.BaseRequestHandler):
    """Passes a request on to the proxy, with the login that the proxy wants."""

    def handle(self):
        head = b""
        while b"\r\n\r\n" not in head:
            part = self.request.recv(65536)
            if not part or len(head) > 1_000_000:
                return
            head += part
        proxy = urlsplit(os.environ.get("HTTPS_PROXY") or os.environ["https_proxy"])
        login = f"{unquote(proxy.username)}:{unquote(proxy.password or '')}"
        login = base64.b64encode(login.encode())
        first, rest = head.split(b"\r\n", 1)
        # One request for each connection, so that each one gets the login.
        rest = re.sub(rb"(?im)^(proxy-)?connection:.*\r\n", b"", rest)
        if not first.startswith(b"CONNECT "):
            rest = b"Connection: close\r\n" + rest
        head = first + b"\r\nProxy-Authorization: Basic " + login + b"\r\n" + rest
        with socket.create_connection((proxy.hostname, proxy.port or 80)) as out:
            out.sendall(head)
            pair = [self.request, out]
            while True:
                for ready in select.select(pair, [], [])[0]:
                    data = ready.recv(65536)
                    if not data:
                        return
                    pair[ready is pair[0]].sendall(data)


class RelayServer(socketserver.ThreadingTCPServer):
    daemon_threads = True
    allow_reuse_address = True


# --- logging in ------------------------------------------------------------


def origin(url):
    parts = urlsplit(url)
    return f"{parts.scheme}://{parts.netloc}"


def visible(page, selector):
    """The first field that can be seen, or None. The page may be changing."""
    try:
        for field in page.locator(selector).all():
            if field.is_visible() and field.is_enabled():
                return field
    except Exception:
        pass
    return None


def wait_for(page, selectors, seconds):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        for selector in selectors:
            if field := visible(page, selector):
                return field
        page.wait_for_timeout(200)
    return None


def type_in(page, field, value, allowed):
    """The page may have moved to another site since the last look."""
    if origin(page.url) not in allowed:
        raise Stop("failed", f"the page moved to {origin(page.url)}")
    try:
        field.fill(value)
    except Exception:
        # The original error can quote the value.
        raise Stop("failed", "a field could not be filled in") from None


def submit(page, field, button):
    try:
        if button:
            page.locator(button).first.click(timeout=5000)
        else:
            field.press("Enter", timeout=5000)
    except Exception:
        # Some pages go on by themselves once a field is full.
        pass


def log_in(page, gateway, args):
    username, password, code = args.username, args.password, args.code
    try:
        page.goto(args.url, wait_until="domcontentloaded")
    except Exception as error:
        # Nothing secret is in play yet.
        why = str(error).splitlines()[0]
        raise Stop("failed", f"the page did not open: {why}") from None
    if not wait_for(page, [password, username], 20):
        raise Stop("failed", "there is no login form on this page")
    # The owner is asked only once there is something to fill in.
    asked = time.monotonic()
    login = gateway.login(args.item, page.url, args.purpose)
    allowed = login["origins"]
    if time.monotonic() - asked > 30:
        # Forms get stale.
        page.reload(wait_until="domcontentloaded")
        wait_for(page, [password, username], 20)

    if field := visible(page, username):
        type_in(page, field, login["username"], allowed)
        if not visible(page, password):
            submit(page, field, args.next)
    field = wait_for(page, [password], 20)
    if not field:
        raise Stop("failed", "the page does not ask for a password")
    type_in(page, field, login["password"], allowed)
    submit(page, field, args.submit)

    sent_code = False
    calm = 0
    end = time.monotonic() + 30
    while time.monotonic() < end:
        page.wait_for_timeout(300)
        # Asked first: a page for the code can have a password field as well.
        if field := visible(page, code):
            calm = 0
            if not sent_code:
                if not login["has_code"]:
                    raise Stop("needs_code", "the site wants a code that the item does not have")
                type_in(page, field, gateway.code(args.item, page.url), allowed)
                submit(page, field, args.submit)
                sent_code = True
        elif visible(page, password):
            calm = 0
        else:
            calm += 1
            if calm >= 7:
                return
    raise Stop("failed", "the site still asks for the login. Look at the screenshot")


def clear(page):
    """So that neither a screenshot nor the agent finds a value in the page."""
    page.evaluate(
        """() => document.querySelectorAll('input').forEach((field) => {
            if (!['hidden', 'submit', 'button', 'checkbox', 'radio'].includes(field.type))
                field.value = '';
        })"""
    )


def run(args):
    gateway = Gateway()
    try:
        from playwright.sync_api import sync_playwright
    except ImportError:
        raise Stop(
            "failed", "run: pip install playwright && playwright install chromium"
        ) from None
    with sync_playwright() as playwright:
        if not is_open(args.port):
            program = args.browser or playwright.chromium.executable_path
            start_browser(program, args.port, args.profile)
        address = f"http://127.0.0.1:{args.port}"
        browser = playwright.chromium.connect_over_cdp(address)
        context = browser.contexts[0]
        page = context.new_page()
        result = {}
        try:
            log_in(page, gateway, args)
            result["status"] = "logged_in"
        except Stop as stop:
            result.update(status=stop.status, reason=str(stop))
        parts = urlsplit(page.url)
        # What follows can hold a key.
        result["url"] = f"{origin(page.url)}{parts.path}"
        result["browser"] = address
        try:
            if result["status"] != "logged_in":
                clear(page)
            picture = args.profile / "login.png"
            page.screenshot(path=picture)
            result["screenshot"] = str(picture)
        except Exception:
            # The result matters more than its picture.
            pass
        return result


def say(text):
    print(text, file=sys.stderr, flush=True)


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "--relay":
        with RelayServer(("127.0.0.1", int(sys.argv[2])), Relay) as server:
            server.serve_forever()
        return 0
    parser = argparse.ArgumentParser(
        description="Log in to a website without seeing the password."
    )
    parser.add_argument("item", help="the ref that find gives")
    parser.add_argument("url", help="the login page")
    parser.add_argument("--purpose", required=True, help="why. The owner reads it")
    parser.add_argument("--port", type=int, default=9333, help="of the browser")
    parser.add_argument(
        "--profile", type=Path, default=Path.home() / ".home-vault-browser"
    )
    parser.add_argument("--browser", help="another Chromium than Playwright's")
    fields = parser.add_argument_group("CSS selectors, when a page is unusual")
    fields.add_argument("--username", default=USERNAME)
    fields.add_argument("--password", default=PASSWORD)
    fields.add_argument("--code", default=CODE)
    fields.add_argument("--next", help="button after the user name")
    fields.add_argument("--submit", help="button after the password")
    args = parser.parse_args()
    try:
        result = run(args)
    except Stop as stop:
        result = {"status": stop.status, "reason": str(stop)}
    except Exception as error:
        # An error's text and trace can quote what was typed.
        result = {"status": "failed", "reason": f"unexpected {type(error).__name__}"}
    print(json.dumps(result))
    return 0 if result["status"] == "logged_in" else 1


if __name__ == "__main__":
    sys.exit(main())
