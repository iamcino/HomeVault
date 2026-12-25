#!/usr/bin/env python3
"""Uses what an owner shared through their Home Vault gateway, from a shell.

    hv.py find github
    hv.py call GitHub GET https://api.github.com/notifications --purpose "..."
    hv.py totp GitHub --purpose "..."
    hv.py plan GitHub Jira --hours 8 --purpose "..."
    hv.py login GitHub https://github.com/login --purpose "..."

`login` works in a browser on this machine. The user name, password and one-time
code go from the gateway straight into the page. They are never printed, logged
or written to a file, so the agent that runs this never sees them.

Each command waits for the owner when it has to. The last line of output is JSON
that says how it went. Only `login` needs more than Python itself:
pip install playwright && playwright install chromium

    HOME_VAULT_GATEWAY   https://<machine>.<tailnet>.ts.net
    HOME_VAULT_TOKEN     the agent's token, or the stand-in that its platform
                         replaces with the token on the way out
    HOME_VAULT_PROXY     a proxy for the gateway only, if it needs one
    HOME_VAULT_CA        a file with the certificate of a web proxy that opens
                         HTTPS, so that the browser accepts it
"""

import argparse
import base64
import hashlib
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

GOOD = ("done", "logged_in", "already_in", "passkey_saved")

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


# Stands in for the browser's own passkeys. The key stays with the owner: what
# has to be signed goes to the gateway, by way of this script.
PASSKEYS = r"""(() => {
  const ask = window.homeVaultPasskey;
  delete window.homeVaultPasskey;
  const bytes = (text) => {
    const plain = atob(text.replaceAll('-', '+').replaceAll('_', '/'));
    return Uint8Array.from(plain, (letter) => letter.charCodeAt(0)).buffer;
  };
  const text = (data) => {
    const view = ArrayBuffer.isView(data)
      ? new Uint8Array(data.buffer, data.byteOffset, data.byteLength)
      : new Uint8Array(data);
    const plain = Array.from(view, (byte) => String.fromCharCode(byte)).join('');
    return btoa(plain).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '');
  };
  const dress = (type, values) => {
    const object = Object.create(type.prototype);
    for (const [name, value] of Object.entries(values))
      Object.defineProperty(object, name, { value, enumerable: true });
    return object;
  };
  const wrap = (answer, response, json) =>
    dress(PublicKeyCredential, {
      id: answer.id,
      rawId: bytes(answer.id),
      type: 'public-key',
      authenticatorAttachment: 'platform',
      response,
      getClientExtensionResults: () => ({}),
      toJSON: () => ({
        id: answer.id,
        rawId: answer.id,
        type: 'public-key',
        authenticatorAttachment: 'platform',
        clientExtensionResults: {},
        response: json,
      }),
    });
  const send = async (request, signal) => {
    signal?.throwIfAborted();
    const stopped = new Promise((_, reject) =>
      signal?.addEventListener('abort', () => reject(signal.reason)),
    );
    const answer = await Promise.race([ask(request), stopped]);
    if (answer.wait) await stopped;
    if (answer.error) throw new DOMException(answer.error, 'NotAllowedError');
    return answer;
  };
  const container = CredentialsContainer.prototype;
  const { create, get } = container;
  container.create = async function (options) {
    const wanted = options?.publicKey;
    if (!wanted) return create.call(this, options);
    if (!wanted.pubKeyCredParams.some((one) => one.alg === -7))
      throw new DOMException('no known kind of key', 'NotSupportedError');
    const answer = await send(
      {
        kind: 'new',
        rp_id: wanted.rp.id ?? location.hostname,
        challenge: text(wanted.challenge),
        user_id: text(wanted.user.id),
        user_name: wanted.user.name,
        exclude: (wanted.excludeCredentials ?? []).map((one) => text(one.id)),
      },
      options.signal,
    );
    const response = dress(AuthenticatorAttestationResponse, {
      clientDataJSON: bytes(answer.client_data),
      attestationObject: bytes(answer.attestation_object),
      getAuthenticatorData: () => bytes(answer.authenticator_data),
      getPublicKey: () => bytes(answer.public_key),
      getPublicKeyAlgorithm: () => -7,
      getTransports: () => ['internal', 'hybrid'],
    });
    return wrap(answer, response, {
      clientDataJSON: answer.client_data,
      attestationObject: answer.attestation_object,
      authenticatorData: answer.authenticator_data,
      publicKey: answer.public_key,
      publicKeyAlgorithm: -7,
      transports: ['internal', 'hybrid'],
    });
  };
  container.get = async function (options) {
    const wanted = options?.publicKey;
    if (!wanted) return get.call(this, options);
    const answer = await send(
      {
        kind: 'sign',
        quiet: options.mediation === 'conditional',
        rp_id: wanted.rpId ?? location.hostname,
        challenge: text(wanted.challenge),
        allow: (wanted.allowCredentials ?? []).map((one) => text(one.id)),
      },
      options.signal,
    );
    const response = dress(AuthenticatorAssertionResponse, {
      clientDataJSON: bytes(answer.client_data),
      authenticatorData: bytes(answer.authenticator_data),
      signature: bytes(answer.signature),
      userHandle: bytes(answer.user_id),
    });
    return wrap(answer, response, {
      clientDataJSON: answer.client_data,
      authenticatorData: answer.authenticator_data,
      signature: answer.signature,
      userHandle: answer.user_id,
    });
  };
  const yes = async () => true;
  PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable = yes;
  PublicKeyCredential.isConditionalMediationAvailable = yes;
})()"""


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
        direct = "127.0.0.1,localhost"
        if proxy := os.environ.get("HOME_VAULT_PROXY"):
            handlers.append(urllib.request.ProxyHandler({"http": proxy, "https": proxy}))
            # Else the gateway may count as an address that needs no proxy.
        elif known := os.environ.get("no_proxy") or os.environ.get("NO_PROXY"):
            direct = f"{known},{direct}"
        # Playwright reaches the browser on this machine, never through a proxy.
        os.environ["no_proxy"] = os.environ["NO_PROXY"] = direct
        # Whether something secret may have reached this process.
        self.gave_secret = False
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
            self.gave_secret |= answer["status"] == "done"
            return answer
        raise Stop(answer["status"], answer["reason"])

    def ask(self, path, body, wait=None):
        """Waits for the owner if it has to, for at most `wait` seconds."""
        body.setdefault("request_id", str(uuid.uuid4()))
        end = time.monotonic() + (float("inf") if wait is None else wait)
        told = False
        while (answer := self.post(path, body))["status"] == "pending":
            if not told and answer["waiting_for"] == "owner":
                say("waiting for the owner, who answers in Home Vault or with: hv approve")
                say(f"request_id: {body['request_id']}")
                told = True
            if time.monotonic() > end:
                break
            time.sleep(3)
        return answer

    def login(self, item, url, purpose):
        return self.ask("/login", {"item": item, "url": url, "purpose": purpose})

    def code(self, item, url):
        return self.post("/login/code", {"item": item, "url": url})["code"]


# --- the browser -----------------------------------------------------------


def is_open(port):
    with socket.socket() as probe:
        probe.settimeout(1)
        return probe.connect_ex(("127.0.0.1", port)) == 0


def wait_until_open(port, what):
    for _ in range(100):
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
    home = None
    if ca := os.environ.get("HOME_VAULT_CA"):
        home = trust(ca, profile / "home")
    detach(command + ["about:blank"], home)
    # Some systems, such as Ubuntu 24.04, do not let programs have a sandbox.
    # Turning Chromium's off would be the wrong way out.
    wait_until_open(port, f"the browser (try {program} --headless=new to see why)")


def detach(command, home=None):
    quiet = subprocess.DEVNULL
    env = {**os.environ, "HOME": str(home)} if home else None
    subprocess.Popen(
        command, stdin=quiet, stdout=quiet, stderr=quiet, start_new_session=True, env=env
    )


def trust(ca, home):
    """Makes a home folder in which Chromium trusts these certificates as well.

    The person's own may be read-only, and other programs need not trust them.
    Certificates are still checked, unlike with Chromium's switches for this.
    """
    if not sys.platform.startswith("linux"):
        raise Stop("failed", "add the certificate to this system's own, not HOME_VAULT_CA")
    try:
        text = Path(ca).read_text()
    except (OSError, ValueError):
        raise Stop("failed", "the file in HOME_VAULT_CA cannot be read") from None
    found = re.findall(r"-----BEGIN CERTIFICATE-----.+?-----END CERTIFICATE-----", text, re.S)
    if not found:
        raise Stop("failed", "the file in HOME_VAULT_CA has no certificate in PEM form")
    store = home / ".pki" / "nssdb"
    store.mkdir(mode=0o700, parents=True, exist_ok=True)
    add = ["certutil", "-d", f"sql:{store}", "-A", "-t", "C,,"]
    try:
        if not (store / "cert9.db").exists():
            certutil(["certutil", "-d", f"sql:{store}", "-N", "--empty-password"])
        for one in found:
            name = hashlib.sha256(one.encode()).hexdigest()
            certutil([*add, "-n", name], one)
    except FileNotFoundError:
        raise Stop("failed", "HOME_VAULT_CA needs certutil: apt install libnss3-tools") from None
    return home


def certutil(command, text=""):
    done = subprocess.run(command, input=text, capture_output=True, text=True)
    if done.returncode:
        raise Stop("failed", f"certutil: {first_line(done.stderr)}")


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


class Passkeys:
    """Answers a page that asks for a passkey."""

    def __init__(self, page, gateway, args):
        self.gateway = gateway
        self.args = args
        self.done = False
        self.stop = None
        page.expose_binding("homeVaultPasskey", self.answer)
        page.add_init_script(PASSKEYS)

    def answer(self, source, wanted):
        kind = wanted.pop("kind")
        # The page only offers it. That is no reason to ask the owner, unless a
        # passkey is what this run is about.
        if wanted.pop("quiet", False) and not self.args.passkey:
            return {"wait": True}
        if kind == "new" and not self.args.add_passkey:
            return {"error": "not wanted now"}
        if source["frame"] != source["page"].main_frame:
            return {"error": "not in a frame"}
        try:
            wanted.update(
                item=self.args.item,
                url=source["page"].url,
                purpose=self.args.purpose,
            )
            answer = self.gateway.ask(f"/passkey/{kind}", wanted)
            self.done = True
            return answer
        except Stop as stop:
            self.stop = stop
            return {"error": "refused"}

    def check(self):
        if self.stop:
            raise self.stop


def moved_on(page, args):
    """Sites send people who are logged in already away from the login page."""
    form = visible(page, args.password) or visible(page, args.username)
    return not form and urlsplit(page.url).path != urlsplit(args.url).path


def find_form(page, args):
    """Whether there is a form to fill in. If not, the session still works."""
    calm = 0
    end = time.monotonic() + 20
    while time.monotonic() < end:
        if wait_for(page, [args.password, args.username], 1):
            return True
        calm = calm + 1 if moved_on(page, args) else 0
        if calm >= 6:
            return False
    raise Stop("failed", "there is no login form on this page")


def use_passkey(page, passkeys, args):
    """Presses the button for passkeys and waits until the site is content."""
    page.goto(args.url, wait_until="domcontentloaded")
    words = re.compile("passkey|security key", re.IGNORECASE)
    if args.submit:
        buttons = [page.locator(args.submit)]
    else:
        buttons = [page.get_by_role(role, name=words) for role in ("button", "link")]
    end = time.monotonic() + 20
    pressed = None
    while not pressed and not passkeys.done and time.monotonic() < end:
        page.wait_for_timeout(300)
        passkeys.check()
        for button in buttons:
            try:
                button.first.click(timeout=500)
                pressed = button.first
                break
            except Exception:
                # Not there yet.
                pass
    if args.passkey and not pressed and not passkeys.done and moved_on(page, args):
        return "already_in"
    end = time.monotonic() + 30
    while not passkeys.done:
        page.wait_for_timeout(300)
        passkeys.check()
        if time.monotonic() > end:
            raise Stop("failed", "the page did not ask for a passkey. Look at the screenshot")
    # Time for the site to check it and go on.
    page.wait_for_timeout(3000)
    if pressed and args.passkey and pressed.is_visible():
        raise Stop("failed", "the site did not go on. Look at the screenshot")
    return "passkey_saved" if args.add_passkey else "logged_in"


def log_in(page, gateway, passkeys, args):
    username, password, code = args.username, args.password, args.code
    try:
        page.goto(args.url, wait_until="domcontentloaded")
    except Exception as error:
        # Nothing secret is in play yet.
        raise Stop("failed", f"the page did not open: {first_line(error)}") from None
    if not find_form(page, args):
        return "already_in"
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
        passkeys.check()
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
                return "logged_in"
    raise Stop("failed", "the site still asks for the login. Look at the screenshot")


def clear(page):
    """So that neither a screenshot nor the agent finds a value in the page."""
    page.evaluate(
        """() => document.querySelectorAll('input').forEach((field) => {
            if (!['hidden', 'submit', 'button', 'checkbox', 'radio'].includes(field.type))
                field.value = '';
        })"""
    )


def browse(gateway, args):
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
            passkeys = Passkeys(page, gateway, args)
            if args.passkey or args.add_passkey:
                result["status"] = use_passkey(page, passkeys, args)
            else:
                result["status"] = log_in(page, gateway, passkeys, args)
        except Stop as stop:
            result.update(status=stop.status, reason=str(stop))
        parts = urlsplit(page.url)
        # What follows can hold a key.
        result["url"] = f"{origin(page.url)}{parts.path}"
        result["browser"] = address
        try:
            if result["status"] not in GOOD:
                clear(page)
            picture = args.profile / "login.png"
            page.screenshot(path=picture)
            result["screenshot"] = str(picture)
        except Exception:
            # The result matters more than its picture.
            pass
        return result


def read_body(text):
    if text == "-":
        return sys.stdin.read()
    return Path(text[1:]).read_text() if text.startswith("@") else text


def use_tool(gateway, args):
    body = {}
    if args.command == "find":
        return gateway.post("/tool/find", {"query": args.query, "skip": args.skip})
    if args.command == "status":
        return gateway.ask("/tool/status", {"request_id": args.request_id}, args.wait)
    if args.command == "plan":
        body = {"items": args.items}
        if args.hours:
            body["hours"] = args.hours
    else:
        body = {"item": args.item}
    if args.command == "call":
        headers = dict(re.split(r":\s*", line, maxsplit=1) for line in args.header)
        body.update(method=args.method, url=args.url, headers=headers)
        if args.body:
            body["body"] = read_body(args.body)
        if args.auth:
            body["auth"] = args.auth
    body["purpose"] = args.purpose
    name = "call_api" if args.command == "call" else args.command
    return gateway.ask(f"/tool/{name}", body, args.wait)


def run(args):
    gateway = Gateway()
    try:
        if args.command == "login":
            return browse(gateway, args)
        return use_tool(gateway, args)
    except Stop:
        raise
    except Exception as error:
        if gateway.gave_secret:
            # Its text and trace can quote what was typed.
            raise
        kind = type(error).__name__
        raise Stop("failed", f"{kind}: {first_line(error)}") from None


def header(line):
    if ":" not in line:
        raise argparse.ArgumentTypeError("write it as NAME: VALUE")
    return line


def first_line(error):
    lines = str(error).strip().splitlines() or ["no reason given"]
    # A proxy's address can hold its password.
    return re.sub(r"//[^/@\s]+@", "//", lines[0])[:300]


def say(text):
    print(text, file=sys.stderr, flush=True)


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "--relay":
        with RelayServer(("127.0.0.1", int(sys.argv[2])), Relay) as server:
            server.serve_forever()
        return 0
    parser = argparse.ArgumentParser(
        description="Use what an owner shared through their Home Vault gateway."
    )
    commands = parser.add_subparsers(dest="command", required=True)

    def command(name, text, purpose=True, wait=True):
        one = commands.add_parser(name, help=text, description=text)
        if purpose:
            one.add_argument("--purpose", required=True, help="why. The owner reads it")
        if wait:
            one.add_argument(
                "--wait", type=int, default=600, help="seconds to wait for the owner"
            )
        return one

    find = command("find", "list what you may use", purpose=False, wait=False)
    find.add_argument("query", nargs="?", default="")
    find.add_argument("--skip", type=int, default=0)
    call = command("call", "call a web API. The secret is filled in on the way")
    call.add_argument("item", help="the ref that find gives")
    call.add_argument("method")
    call.add_argument("url")
    call.add_argument("--header", action="append", default=[], type=header)
    call.add_argument("--body", help="text, @FILE, or - for the input")
    call.add_argument("--auth", help="bearer (default), basic, or header:NAME")
    totp = command("totp", "get a one-time code")
    totp.add_argument("item", help="the ref that find gives")
    plan = command("plan", "ask once for a whole piece of work")
    plan.add_argument("items", nargs="+", help="the refs that find gives")
    lasts = plan.add_mutually_exclusive_group(required=True)
    lasts.add_argument("--hours", type=int, help="for work that ends")
    lasts.add_argument(
        "--until-stopped", action="store_true", help="for work that goes on, such as each day"
    )
    status = command("status", "go on with an earlier request", purpose=False)
    status.add_argument("request_id")
    login = command("login", "log in to a website in the browser here", wait=False)
    login.add_argument("item", help="the ref that find gives")
    login.add_argument("url", help="the login page")
    way = login.add_mutually_exclusive_group()
    way.add_argument("--passkey", action="store_true", help="log in with the item's passkey")
    way.add_argument(
        "--add-passkey",
        action="store_true",
        help="make a passkey on this settings page, once logged in",
    )
    login.add_argument("--port", type=int, default=9333, help="of the browser")
    login.add_argument(
        "--profile", type=Path, default=Path.home() / ".home-vault-browser"
    )
    login.add_argument("--browser", help="another Chromium than Playwright's")
    fields = login.add_argument_group("CSS selectors, when a page is unusual")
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
    return 0 if result["status"] in GOOD else 1


if __name__ == "__main__":
    sys.exit(main())
