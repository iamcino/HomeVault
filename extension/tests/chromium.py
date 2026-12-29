#!/usr/bin/env python3
"""The extension in a real Chromium, against a real server and no desktop app.

    python3 extension/pack.py
    cargo build -p vault-server -p vault-cli
    python3 extension/tests/chromium.py [folder for pictures]

Needs Playwright for Python with its Chromium.
"""

import base64
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import time

from playwright.sync_api import expect, sync_playwright

import common

HERE = pathlib.Path(__file__).resolve().parent
EXTENSION = pathlib.Path(os.environ.get("HOME_VAULT_EXTENSION", HERE.parent / "dist" / "chromium"))
ID = "mhifmhkbphedaepicmajcbobhaoeblmn"

# What can be seen of the vault: houses in the town, or drawers in the cabinet.
HERE_NOW = "[data-item]:not([inert])"
QR = pathlib.Path(HERE / "qr.html").read_text("utf-8")


class Test:
    def __init__(self, context, site, pictures):
        self.context = context
        self.site = site
        self.pictures = pictures
        self.master = common.MASTER

    def picture(self, page, name):
        if self.pictures:
            page.screenshot(path=f"{self.pictures}/{name}.png")

    def looks(self, page, name):
        """The same page in every material, light and dark."""
        if not self.pictures:
            return
        for material in ("classic", "porcelain", "glass", "paper", "ink", "wool"):
            page.evaluate("name => homeVaultLook.choose(name)", material)
            self.looks_of(page, name, material)
        page.evaluate("homeVaultLook.choose('porcelain')")

    def looks_of(self, page, name, material):
        for scheme in ("light", "dark") if self.pictures else ():
            page.emulate_media(color_scheme=scheme)
            page.wait_for_timeout(1000)
            self.picture(page, f"look-{name}-{material}-{scheme}")
        page.emulate_media(color_scheme="light")

    def own(self, path):
        page = self.context.new_page()
        page.goto(f"chrome-extension://{ID}/{path}")
        return page

    def tell(self, message):
        """What the popup would ask. The popup itself cannot be opened here."""
        page = self.own("setup.html")
        result = page.evaluate("message => chrome.runtime.sendMessage(message)", message)
        page.close()
        return result

    def out(self, page):
        out = page.locator("#out")
        expect(out).not_to_be_empty()
        return out.inner_text()

    def press_in_window(self, page, start, press, name=None):
        with self.context.expect_page() as window:
            page.evaluate(start)
        window = window.value
        window.wait_for_load_state()
        if name:
            window.get_by_role("button").first.wait_for()
            self.picture(window, name)
        press(window)
        return self.out(page)

    def set_up(self, server, invite):
        page = self.own("setup.html")
        expect(page.get_by_label("Server address")).to_be_visible()
        self.picture(page, "setup")
        self.looks(page, "setup")
        page.get_by_role("button", name="Create a new account").click()
        page.get_by_label("Server address").fill(server)
        page.get_by_label("Invite code").fill(invite)
        page.get_by_label("Account name").fill("ann")
        page.get_by_label("Master password", exact=True).fill(common.MASTER)
        page.get_by_label("Master password again").fill(common.MASTER + "x")
        page.get_by_role("button", name="Create account").click()
        expect(page.get_by_role("alert")).to_have_text("The two passwords are not the same.")
        self.picture(page, "register")
        page.get_by_label("Master password again").fill(common.MASTER)
        page.get_by_role("button", name="Create account").click()
        expect(page.locator(".code")).to_have_text(re.compile(r"^[A-Z2-7-]{30,}$"), timeout=20000)
        self.recovery = page.locator(".code").inner_text()
        self.picture(page, "recovery")
        page.get_by_role("button", name="I have stored it").click()
        expect(page.get_by_text("Home Vault is ready")).to_be_visible()
        self.picture(page, "ready")
        page.close()

    def same_keys_as_the_app(self):
        """The same numbers as in crates/core/src/link.rs."""
        page = self.own("setup.html")
        keys = page.evaluate("""async code => {
            const { bytesOfCode, keysOfCode } = await import("./link.js");
            const keys = await keysOfCode(bytesOfCode(code), true);
            const hex = async key => [...new Uint8Array(await crypto.subtle.exportKey("raw", key))]
                .map(byte => byte.toString(16).padStart(2, "0")).join("");
            return [keys.id, await hex(keys.toApp), await hex(keys.toBrowser)];
        }""", "abcd-efgh-ijkl-mnop-qrst-uvwx-yz23-4567")
        assert keys == [
            "abcf56b2209a5e9f",
            "70062182c3a94ffbe62fdc7e5fe3b5ce93c6a764d8a9840195153a90d612728f",
            "aeb416ad0063536c2637c17b6bc966cd756324af101dce6eea2c383a4a2644bd",
        ], keys
        page.close()

    def save_login(self):
        page = self.context.new_page()
        page.goto(self.site)
        page.locator("[name=user]").fill("ann@example.com")
        page.locator("[name=password]").fill("first password")
        page.get_by_role("button", name="Log in").click()
        page.wait_for_url("**/welcome*")
        bar = page.get_by_role("dialog", name="Save this login for localhost?")
        expect(bar).to_be_visible()
        time.sleep(0.4)
        self.picture(page, "save")
        bar.get_by_role("button", name="Save").click()
        expect(page.get_by_role("status")).to_contain_text("Home Vault: Saved")
        page.close()

    def save_quick_login(self):
        """The page is sent before the extension knew what it is for."""
        page = self.context.new_page()
        page.add_init_script(
            """
            const send = () => {
              const form = document.querySelector("#login");
              if (!form) return;
              form.user.value = "quick@example.com";
              form.password.value = "quick password";
              form.requestSubmit();
            };
            addEventListener("DOMContentLoaded", () => setTimeout(send));
            """
        )
        page.goto(self.site)
        bar = page.get_by_role("dialog", name="Save this login for localhost?")
        bar.get_by_role("button", name="No", exact=True).click()
        page.close()

    def leave_a_site_alone(self):
        def log_in():
            page = self.context.new_page()
            page.goto(self.site)
            page.locator("[name=user]").fill("bob@example.com")
            page.locator("[name=password]").fill("not worth keeping")
            page.get_by_role("button", name="Log in").click()
            page.wait_for_url("**/welcome*")
            return page, page.get_by_role("dialog", name="Save this login for localhost?")

        page, bar = log_in()
        bar.get_by_role("button", name="Never here").click()
        expect(page.get_by_role("status")).to_contain_text("It will not ask here again")
        page.close()
        page, bar = log_in()
        page.wait_for_timeout(1500)
        expect(bar).to_have_count(0)
        page.close()
        # Nobody can read there which site it is.
        assert self.tell({"type": "is-quiet", "url": self.site}) == {"quiet": True}
        assert self.tell({"type": "is-quiet", "url": "https://example.com/"}) == {"quiet": False}
        self.tell({"type": "ask-again", "url": self.site})
        page, bar = log_in()
        bar.get_by_role("button", name="No", exact=True).click()
        page.close()

    def make_password_on_a_site(self):
        """The way it was chosen for the last one, in had_back."""
        page = self.context.new_page()
        page.goto(self.site)
        page.evaluate("""() => {
            const form = document.createElement("form");
            form.innerHTML = "<input name=new type=password autocomplete=new-password>";
            document.body.prepend(form);
        }""")
        expect(page.get_by_role("button", name="accounts for this site")).to_have_count(4)
        box = page.locator("[name=new]").bounding_box()
        page.mouse.click(box["x"] + box["width"] - 20, box["y"] + box["height"] / 2)
        row = page.get_by_role("button", name="Create a strong password")
        row.wait_for()
        time.sleep(0.4)
        row.click()
        expect(page.locator("[name=new]")).to_have_value(re.compile("^[A-Za-z0-9]{12}$"))
        page.close()

    def fill_login(self, path):
        page = self.context.new_page()
        page.goto(self.site + path)
        marks = page.get_by_role("button", name="accounts for this site")
        expect(marks).to_have_count(3)
        marks.nth(1).click()
        row = page.get_by_role("button", name="ann@example.com")
        row.wait_for()
        # A page cannot press it.
        page.evaluate("document.querySelector('home-vault').shadowRoot.querySelector('.card button').click()")
        assert page.locator("[name=password]").input_value() == ""
        time.sleep(0.4)
        self.picture(page, "list" + path.replace("/", "-"))
        row.click()
        expect(page.locator("[name=password]")).to_have_value("first password")
        expect(page.locator("[name=user]")).to_have_value("ann@example.com")
        expect(page.get_by_role("status")).to_contain_text("Filled in")
        self.picture(page, "filled" + path.replace("/", "-"))
        page.close()

    def worker(self):
        # The page for phones has a worker too.
        return next(one for one in self.context.service_workers if one.url.startswith("chrome-extension://"))

    def keys(self, page):
        """What the browser says once people press the keys for filling in."""
        page.bring_to_front()
        self.worker().evaluate("chrome.commands.onCommand.dispatch('fill')")

    def fill_with_keys(self):
        page = self.context.new_page()
        page.goto(self.site)
        page.evaluate("document.getElementById('code').remove()")
        expect(page.get_by_role("button", name="accounts for this site")).to_have_count(2)
        self.keys(page)
        expect(page.locator("[name=password]")).to_have_value("first password")
        page.evaluate("document.querySelectorAll('form, input').forEach((one) => one.remove())")
        expect(page.get_by_role("button", name="accounts for this site")).to_have_count(0)
        self.keys(page)
        expect(page.get_by_role("status")).to_contain_text("There is nothing to fill in on this page")
        page.close()

    def fill_card(self):
        """In the page, and in a part from another site, as many shops have it."""
        form = '''<form>
            <input name=name autocomplete=cc-name><input name=number autocomplete=cc-number inputmode=numeric>
            <select name=month autocomplete=cc-exp-month><option value="">MM<option value=1>January<option value=9>September</select>
            <select name=year autocomplete=cc-exp-year><option value="">YY<option>2029<option>2030</select>
            <input name=cvc type=password placeholder="Security code"></form>'''
        guessed = "<form><input name=cardNumber><input name=expiry placeholder='MM / YY'><input name=cvv type=tel></form>"
        page = self.context.new_page()
        page.goto(self.site)
        page.evaluate("form => { document.body.innerHTML = form; }", form)
        mark = page.get_by_role("button", name="accounts for this site")
        # One for the card, and none that takes its code for a password.
        expect(mark).to_have_count(1)
        mark.click()
        row = page.get_by_role("button", name="Ends in 1111, goes to localhost")
        row.wait_for()
        time.sleep(0.4)
        self.picture(page, "card-list")
        row.click()
        for name, value in {"name": "ANN", "number": "4111111111111111", "month": "9", "year": "2030", "cvc": "123"}.items():
            expect(page.locator(f"[name={name}]")).to_have_value(value)
        page.get_by_role("status").wait_for()
        page.evaluate("form => { document.body.innerHTML = form; }", guessed)
        expect(mark).to_have_count(1)
        self.keys(page)
        row.wait_for()
        expect(row).to_be_focused()
        time.sleep(0.4)
        page.keyboard.press("Enter")
        for name, value in {"cardNumber": "4111111111111111", "expiry": "09/30", "cvv": "123"}.items():
            expect(page.locator(f"[name={name}]")).to_have_value(value)

        elsewhere = self.site.replace("localhost", "pay.localhost")
        page.evaluate("([html, src]) => { document.body.innerHTML = `<iframe width=600 height=400 src='${src}'></iframe>`; }", [form, elsewhere])
        part = page.frame_locator("iframe")
        part.locator("body").evaluate("(body, form) => { body.innerHTML = `<input name=user autocomplete=username><input type=password>` + form; }", form)
        inside = part.get_by_role("button", name="accounts for this site")
        expect(inside).to_have_count(1)
        inside.click()
        row = part.get_by_role("button", name="Ends in 1111, goes to pay.localhost")
        row.wait_for()
        time.sleep(0.4)
        row.click()
        expect(part.locator("[name=number]")).to_have_value("4111111111111111")
        page.close()

    def fill_code(self):
        page = self.context.new_page()
        page.goto(self.site)
        code = {"type": "fill", "url": self.site, "values": {"code": {"value": "123456"}}}
        send = "async code => { const [tab] = await chrome.tabs.query({url: code.url + '/*'}); await chrome.tabs.sendMessage(tab.id, code); }"
        worker = self.worker()
        page.get_by_role("button", name="accounts for this site").first.wait_for()
        worker.evaluate(send, code)
        expect(page.locator("[name=otp]")).to_have_value("123456")
        # One box for each digit.
        page.evaluate("document.getElementById('code').remove(); boxes.hidden = false")
        worker.evaluate(send, code)
        boxes = page.locator("#boxes input")
        assert [boxes.nth(at).input_value() for at in range(6)] == list("123456")
        # Not when the tab went on to another site meanwhile.
        code["values"]["code"]["value"] = "999999"
        worker.evaluate(send.replace("tab.id, code", "tab.id, {...code, url: 'https://example.com'}"), code)
        assert boxes.first.input_value() == "1"
        page.close()

    def passkeys(self):
        page = self.context.new_page()
        page.goto(self.site)
        create = lambda window: window.get_by_role("button", name="Create passkey").click()
        log_in = lambda window: window.get_by_role("button", name="Log in").click()
        made = self.press_in_window(page, "start(create())", create, "passkey-new")
        assert made.startswith("done"), made
        assert '"rk":true' in made, made
        got = self.press_in_window(page, "start(login())", log_in, "passkey-use")
        assert got == 'done "right"', got
        # A second one for the same account is not made.
        page.evaluate("start(create('ann@example.com', {excludeCredentials: [{type: 'public-key', id: known.id}]}))")
        assert self.out(page).startswith("InvalidStateError"), self.out(page)
        # Closing the window is a no.
        got = self.press_in_window(page, "start(login())", lambda window: window.close())
        assert got.startswith("NotAllowedError"), got
        # From the list under the field, without a window.
        page.evaluate("start(login({mediation: 'conditional'}))")
        time.sleep(0.5)
        page.get_by_role("button", name="accounts for this site").first.click()
        row = page.get_by_role("button", name="Passkey")
        row.wait_for()
        time.sleep(0.4)
        self.picture(page, "list-passkey")
        row.click()
        assert self.out(page) == 'done "right"', self.out(page)
        # While locked, the window asks for the master password first.
        self.tell({"type": "lock"})

        def unlock(window):
            window.get_by_label("Master password").fill("wrong password")
            window.get_by_role("button", name="Unlock").click()
            expect(window.get_by_role("alert")).to_have_text("The master password is wrong", timeout=20000)
            window.get_by_label("Master password").fill(common.MASTER)
            window.get_by_role("button", name="Unlock").click()
            log_in(window)

        got = self.press_in_window(page, "start(login())", unlock, "passkey-locked")
        assert got == 'done "right"', got
        page.close()

    def other_sites_get_nothing(self):
        url = "https://localhost.example.com/"
        assert self.tell({"type": "logins", "url": url}) == {"items": []}
        id = self.tell({"type": "logins", "url": self.site})["items"][0]["id"]
        answer = self.tell({"type": "fill-page", "url": url, "id": id, "tab": 1})
        assert "another site" in answer["failed"], answer

    def stays_unlocked(self):
        assert self.tell({"type": "change", "wanted": {"stay": True}}) == {}
        # The page for phones has a worker too.
        worker = next(one for one in self.context.service_workers if one.url.startswith("chrome-extension://"))
        # Any page asks how things are, also while the vault is being opened.
        for _ in range(3):
            self.tell({"type": "lock"})
            page = self.own("setup.html")
            opened = page.evaluate("""async (password) => {
                const tell = (message) => chrome.runtime.sendMessage(message);
                let done = false;
                const unlocked = tell({ type: "unlock", password }).finally(() => (done = true));
                while (!done) await tell({ type: "status" });
                return [await unlocked, await tell({ type: "status" })];
            }""", self.master)
            page.close()
            assert opened == [{"state": "open"}, {"by": "server", "state": "open"}], opened
        # As after a new start of the browser.
        worker.evaluate("async () => { await chrome.storage.session.clear(); await chrome.offscreen.closeDocument(); }")
        assert self.tell({"type": "status"}) == {"by": "server", "state": "open"}
        self.tell({"type": "change", "wanted": {"stay": False}})
        worker.evaluate("async () => { await chrome.storage.session.clear(); await chrome.offscreen.closeDocument(); }")
        assert self.tell({"type": "status"}) == {"by": "server", "state": "locked"}

    def vault_page(self):
        page = self.own("vault.html")
        page.set_viewport_size({"width": 1100, "height": 720})
        status = page.get_by_role("status")
        page.locator(HERE_NOW).first.click()
        # Secrets are not on the page before they are asked for.
        password = page.locator("div.field").filter(has=page.get_by_text("Password", exact=True))
        expect(password).to_contain_text("••••")
        password.get_by_role("button", name="Show").click()
        expect(password).not_to_contain_text("••••")
        password.get_by_role("button", name="Copy Password").click()
        expect(status).to_have_text("Copied")

        page.get_by_role("button", name="Add item").first.click()
        page.get_by_label("Name", exact=True).fill("Router")
        page.get_by_label("User name").fill("admin")
        page.get_by_role("button", name="Create a strong password").click()
        expect(page.get_by_label("Password", exact=True)).to_have_value(re.compile(".{16,}"))
        page.get_by_label("One-time code setup").fill("not a code!")
        page.get_by_label("Website").fill("https://router.example")
        page.get_by_role("button", name="Add an address").click()
        page.get_by_label("Website").nth(1).fill("nas.lan/router")
        page.get_by_label("Matches").nth(1).select_option("path")
        page.get_by_role("button", name="Save", exact=True).click()
        expect(status).to_have_text("This is not a one-time code setup")
        page.get_by_label("One-time code setup").fill("JBSWY3DPEHPK3PXP")
        page.get_by_role("button", name="Save", exact=True).click()
        expect(page.get_by_role("heading", name="Router")).to_be_visible()
        expect(page.locator(".code-now")).to_have_text(re.compile(r"^\d{3} \d{3}$"))

        page.get_by_role("button", name="Agents", exact=True).click()
        self.picture(page, "vault-no-agents")
        page.get_by_label("Agent name").fill("Claude")
        page.get_by_role("button", name="Add agent").click()
        expect(page.locator(".field").get_by_text("hv agent join --server")).to_be_visible()
        self.picture(page, "vault-agent-code")
        page.get_by_role("button", name="Done").click()

        page.get_by_role("button", name="Passwords", exact=True).click()
        page.get_by_label("Search the vault").fill("router")
        # The town of before stands until the new one is planned.
        expect(page.locator(HERE_NOW)).to_have_text([re.compile("Router")])
        page.locator(HERE_NOW).click()
        self.add_here(page, "Let an agent use it")
        share = page.get_by_label("claude", exact=True)
        expect(share).to_have_value("no")
        share.select_option("ask")
        browser = page.get_by_label("Log in to websites")
        expect(browser).to_be_enabled()
        browser.click()
        expect(browser).to_be_checked()
        expect(share).to_have_value("ask")
        page.get_by_label("Search the vault").fill("")
        expect(browser).to_be_enabled()
        self.picture(page, "vault")
        self.looks(page, "vault")
        page.get_by_role("button", name="Edit", exact=True).click()
        expect(page.get_by_role("heading", name="Edit")).to_be_visible()
        expect(page.get_by_label("Matches").nth(1)).to_have_value("path")
        self.picture(page, "vault-edit")
        page.get_by_label("Name", exact=True).fill("Router at home")
        page.get_by_role("button", name="Save", exact=True).click()
        expect(page.get_by_role("heading", name="Router at home")).to_be_visible()
        page.set_viewport_size({"width": 420, "height": 720})
        self.picture(page, "vault-narrow")
        page.set_viewport_size({"width": 1100, "height": 720})

        page.get_by_role("button", name="Agents", exact=True).click()
        expect(page.get_by_text("Items it may use: 1")).to_be_visible()
        self.picture(page, "vault-agents")
        page.get_by_role("button", name="Delete", exact=True).click()
        page.get_by_role("button", name="Press again").click()
        expect(page.get_by_text("No agents yet")).to_be_visible()
        page.get_by_role("button", name="Passwords", exact=True).click()
        page.locator(HERE_NOW).filter(has_text="Router").click()
        page.get_by_role("button", name="Delete", exact=True).click()
        page.get_by_role("button", name="Press again").click()
        expect(page.get_by_text("Router")).to_have_count(0)

        self.streets(page)
        self.own_things(page)
        self.had_back(page)
        self.duplicates(page)
        self.exchange(page)
        page.get_by_role("button", name="Passwords", exact=True).click()

        # Nothing of the vault stays on the page once it is locked.
        page.get_by_role("button", name="Lock", exact=True).click()
        # The form for exporting asks for the master password as well.
        expect(page.get_by_role("heading", name="Your vault is locked")).to_be_visible()
        password = page.get_by_label("Master password")
        expect(page.get_by_text("ann@example.com")).to_have_count(0)
        password.fill(common.MASTER)
        page.keyboard.press("Enter")
        expect(page.locator(HERE_NOW).first).to_be_visible(timeout=20000)
        page.close()

    def agents_that_wait(self):
        """An agent runs on some machine. The page answers it, and pairs a
        phone that can."""
        home = tempfile.TemporaryDirectory()
        env = {**os.environ, "HOME_VAULT_HOME": home.name}

        def hv(*args, **more):
            return subprocess.Popen([common.HV, *args], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, env=env | more, stdin=subprocess.PIPE)

        def owner(*args, more=""):
            running = hv(*args, "--password-stdin")
            out, why = running.communicate(f"{common.MASTER}\n{more}\n", timeout=60)
            assert running.returncode == 0, why
            return out

        owner("login", "--name", "ann", "--server", self.server)
        owner("add", "Bank", "--username", "ann", more="s3cret")
        ticket = re.search(r"HV_AGENT=(\S+)", owner("agent", "add", "claude-code")).group(1)
        owner("share", "Bank", "claude-code")
        use = lambda: hv("run", "--purpose", "Pay the rent", "--env", "X=hv://Bank/password", "--", "sh", "-c", "echo got $X", HV_AGENT=ticket)

        page = self.own("vault.html")
        page.set_viewport_size({"width": 1100, "height": 720})
        expect(page.locator(HERE_NOW).first).to_be_visible()
        asked = use()
        card = page.locator(".door form")
        # The page looks every five seconds.
        expect(card).to_contain_text("Claude Code wants to use Bank", timeout=20000)
        expect(card).to_contain_text("Pay the rent")
        self.picture(page, "door")
        self.looks(page, "door")
        badge = "chrome.action.getBadgeText({})"
        assert page.evaluate(badge) == "1"
        card.get_by_role("button", name="Refuse").click()
        expect(page.get_by_role("status")).to_have_text("Claude Code was refused")
        assert "the owner said no" in asked.communicate(timeout=30)[1]
        expect(card).to_have_count(0)

        asked = use()
        card.get_by_label("Allow for").select_option("Another time")
        card.get_by_role("button", name="Allow").click()
        expect(page.get_by_role("status")).to_have_text("Type a number")
        card.get_by_label("How long").fill("3")
        card.get_by_label("Unit").select_option("hours")
        self.picture(page, "door-time")
        # A program that can press buttons here is not enough.
        card.get_by_role("button", name="Allow").click()
        expect(page.get_by_role("status")).to_have_text("Master password to allow it")
        password = card.get_by_label("Master password to allow it")
        password.fill("not this one")
        card.get_by_role("button", name="Allow").click()
        expect(page.get_by_role("status")).to_have_text("The master password is wrong", timeout=20000)
        assert asked.poll() is None
        password.fill(common.MASTER)
        card.get_by_role("button", name="Allow").click()
        assert "got" in asked.communicate(timeout=30)[0]
        assert "got" in use().communicate(timeout=30)[0], "it asked again"
        assert page.evaluate(badge) == ""

        page.get_by_role("button", name="Account", exact=True).click()
        page.locator("summary", has_text="Phones").click()
        page.get_by_role("button", name="Answer agents from a phone").click()
        code = page.get_by_role("img", name="QR code")
        expect(code).to_be_visible()
        self.picture(page, "door-phone")
        link = code.evaluate("""async (canvas) => {
            const { default: start, read_qr } = await import(chrome.runtime.getURL("wasm/vault.js"));
            await start();
            const big = Object.assign(document.createElement("canvas"), { width: canvas.width * 6, height: canvas.height * 6 });
            const pen = big.getContext("2d");
            pen.imageSmoothingEnabled = false;
            pen.drawImage(canvas, 0, 0, big.width, big.height);
            const { data } = pen.getImageData(0, 0, big.width, big.height);
            return read_qr(Uint8Array.from({ length: data.length / 4 }, (_, at) => data[at * 4]), big.width)[0];
        }""")
        assert link.startswith(f"{self.server}/phone#"), link
        phone = self.context.new_page()
        phone.goto(link)
        phone.get_by_label("Name of this phone").fill("Pixel")
        phone.get_by_role("button", name="Pair this phone").click()
        expect(phone.get_by_role("heading", name="Nobody is waiting")).to_be_visible()
        expect(page.get_by_role("status")).to_have_text("Pixel is paired")
        page.get_by_role("button", name="Delete Pixel").click()
        page.get_by_role("button", name="Delete Pixel").click()
        expect(page.get_by_role("button", name="Delete Pixel")).to_have_count(0)
        phone.close()

        owner("agent", "remove", "claude-code")
        owner("rm", "Bank")
        hv("broker", "--stop").wait()
        owner("logout")
        home.cleanup()
        page.close()

    def streets(self, page):
        whole = page.get_by_role("button", name="The whole town")
        page.get_by_role("button", name="Add a street").click()
        page.get_by_label("Name of the street").fill("Work")
        page.get_by_role("button", name="Save", exact=True).click()
        expect(page.get_by_label("Name of the street")).to_have_count(0)
        self.add(page, "Office", "https://office.example", "a fine long password 1")
        expect(page.get_by_label("Which street this is on").locator("option:checked")).to_have_text("Work")
        page.get_by_role("button", name="Work").click()
        expect(page.locator(HERE_NOW)).to_have_count(1)
        page.get_by_role("button", name="Rename").click()
        page.get_by_label("Name of the street").fill("Office street")
        page.get_by_role("button", name="Save", exact=True).click()
        expect(page.get_by_role("button", name="Office street")).to_have_attribute("aria-current", "true")
        page.wait_for_timeout(900)
        self.picture(page, "town-street")
        whole.click()
        # What is dropped on a street moves there.
        page.locator("[data-item]").filter(has_text="localhost").first.drag_to(page.get_by_role("button", name="Office street"))
        expect(page.get_by_role("button", name="Office street")).to_contain_text("2")
        page.get_by_role("button", name="Office street").click()
        page.get_by_role("button", name="Remove street").click()
        page.get_by_role("button", name="Press again").click()
        expect(page.get_by_role("button", name="Office street")).to_have_count(0)
        # The same items as drawers.
        count = 2
        expect(page.locator(HERE_NOW)).to_have_count(count)
        page.get_by_role("button", name="Show the cabinet").click()
        expect(page.locator(".drawer")).to_have_count(count)
        self.picture(page, "cabinet")
        page.get_by_role("button", name="Show the town").click()
        expect(page.locator(".town [data-item]")).to_have_count(count)

    def add(self, page, name, url, password, username="ann"):
        page.get_by_role("button", name="Add item").first.click()
        page.get_by_label("Name", exact=True).fill(name)
        page.get_by_label("User name").fill(username)
        page.get_by_label("Password", exact=True).fill(password)
        page.get_by_label("Website").fill(url)
        page.get_by_role("button", name="Save", exact=True).click()
        expect(page.get_by_role("heading", name=name)).to_be_visible()

    def add_here(self, page, what):
        page.get_by_role("button", name="Add", exact=True).click()
        page.locator(".more").get_by_role("button", name=what, exact=True).click()

    def had_back(self, page):
        """The password from before, and what was deleted."""
        page.locator(HERE_NOW).filter(has_text="Office").first.click()
        page.get_by_role("button", name="Edit", exact=True).click()
        page.get_by_role("button", name="Create a strong password").click()
        for _ in range(4):
            page.get_by_role("button", name="Shorter").click()
        page.get_by_role("button", name="Symbols").click()
        password = page.get_by_label("Password", exact=True)
        expect(password).to_have_value(re.compile("^[A-Za-z0-9]{12}$"))
        easy = page.get_by_role("button", name="Easy to read and type by hand")
        easy.click()
        expect(password).to_have_value(re.compile("^[A-Z][a-z]{22}[0-9]$"))
        self.picture(page, "making")
        easy.click()
        for _ in range(5):
            page.get_by_role("button", name="Shorter").click()
        expect(password).to_have_value(re.compile("^[A-Za-z0-9]{12}$"))
        page.get_by_role("button", name="Save", exact=True).click()
        page.locator("div.field").filter(has_text="Old passwords, 1").get_by_role("button", name="Show").click()
        old = page.locator("div.field").filter(has_text="Used until")
        old.get_by_role("button", name="Show").click()
        expect(old).to_contain_text("a fine long password 1")
        self.picture(page, "old")
        page.get_by_role("button", name="Delete", exact=True).click()
        page.get_by_role("button", name="Press again").click()
        expect(page.get_by_role("status")).to_have_text("In the trash for 30 days")
        page.get_by_role("button", name="Account", exact=True).click()
        page.locator("summary").filter(has_text="Trash").click()
        self.picture(page, "trash")
        page.get_by_role("button", name="Put back Office").click()
        expect(page.get_by_role("status")).to_have_text("It is back")
        page.get_by_role("button", name="Passwords", exact=True).click()
        expect(page.locator(HERE_NOW).filter(has_text="Office").first).to_be_visible()

        page.get_by_role("button", name="Add item").first.click()
        page.get_by_label("Kind").select_option("card")
        page.get_by_label("Name", exact=True).fill("Visa")
        page.get_by_label("Card number").fill("4111 1111 1111 1111")
        page.get_by_label("Cardholder").fill("ANN")
        page.get_by_label("Expiry month").fill("9")
        page.get_by_label("Expiry year").fill("2030")
        page.get_by_label("Security code").fill("123")
        self.picture(page, "card")
        page.get_by_role("button", name="Save", exact=True).click()
        expect(page.get_by_role("heading", name="Visa")).to_be_visible()
        expect(page.locator(".detail")).to_contain_text("ANN")
        self.fill_card()
        page.bring_to_front()
        page.get_by_role("button", name="Delete", exact=True).click()
        page.get_by_role("button", name="Press again").click()
        expect(page.locator(HERE_NOW).filter(has_text="Visa")).to_have_count(0)

    def own_things(self, page):
        """What only the person sees of an item."""
        status = page.get_by_role("status")
        page.locator(HERE_NOW).filter(has_text="Office").click()
        self.add_here(page, "2FA recovery codes")
        page.get_by_label("2FA recovery codes").fill("Your codes:\n1. aaaa-1111   2. bbbb-2222\n3. cccc-3333")
        page.get_by_role("button", name="Save", exact=True).click()
        expect(page.get_by_text("3 left")).to_be_visible()
        assert "aaaa" not in page.locator("main").inner_text()
        page.get_by_role("button", name="Copy and mark as used").first.click()
        expect(page.get_by_text("2 left")).to_be_visible()
        page.get_by_role("button", name="Show 2FA recovery codes").click()
        expect(page.locator(".one-code.used")).to_have_text("aaaa-1111")
        self.add_here(page, "Add a hidden field")
        page.get_by_label("Name, such as PIN").fill("PIN")
        page.get_by_label("What to hide").fill("2468")
        page.get_by_role("button", name="Save", exact=True).click()
        pin = page.locator("div.field").filter(has=page.get_by_text("PIN", exact=True))
        expect(pin).to_contain_text("••••")
        pin.get_by_role("button", name="Show").click()
        expect(pin).to_contain_text("2468")
        self.picture(page, "house")
        for link, fine in ((f"{self.site}/no-logo", False), (f"{self.site}/logo.svg", True)):
            self.add_here(page, "Logo")
            page.get_by_label("Link to a PNG or SVG").fill(link)
            page.get_by_role("button", name="Save", exact=True).click()
            if fine:
                expect(page.locator(".detail img.sign")).to_be_visible()
            else:
                expect(status).to_have_text("There is no picture to be had from this link")
                page.get_by_role("button", name="Cancel").click()
        size = page.evaluate("[document.querySelector('.detail img.sign').naturalWidth, document.querySelector('.detail img.sign').naturalHeight]")
        assert size == [128, 64], size
        page.get_by_role("button", name="Edit PIN").click()
        page.get_by_label("PIN", exact=True).fill("")
        page.get_by_role("button", name="Save", exact=True).click()
        # The saved item is drawn again.
        expect(page.locator("form.asks")).to_have_count(0)
        expect(page.get_by_text("PIN", exact=True)).to_have_count(0)

    def duplicates(self, page):
        status = page.get_by_role("status")
        self.add(page, "Office again", "https://office.example/login", "another long password 2")
        twice = page.get_by_role("button", name="Duplicates")
        expect(twice).to_be_visible()
        twice.click()
        expect(page.get_by_text("The copies differ.")).to_be_visible()
        page.get_by_role("button", name="Show passwords").click()
        expect(page.get_by_text("another long password 2")).to_be_visible()
        self.picture(page, "twice")
        page.get_by_role("radio", name="Office again").check(force=True)
        page.get_by_role("button", name="Merge", exact=True).click()
        expect(status).to_have_text("Merged")
        expect(page.get_by_role("heading", name="No duplicates left")).to_be_visible()
        page.get_by_role("button", name="Undo").click()
        expect(page.get_by_role("heading", name="Tidy up duplicates")).to_be_visible()
        page.get_by_role("button", name="Keep apart").click()
        page.get_by_role("button", name="Done").click()
        expect(page.locator(HERE_NOW).filter(has_text="Office")).to_have_count(2)
        expect(twice).to_have_count(0)

    def exchange(self, page):
        """Passwords from another app, and for one."""
        status = page.get_by_role("status")
        rows = "".join(f"Site {at},https://s{at}.example,me,pw{at},\n" for at in range(23))
        table = "name,url,username,password,note\n" + rows

        def sheet():
            page.get_by_role("button", name="Account").click()
            made = page.locator("details").filter(has_text="Import and export")
            if made.get_attribute("open") is None:
                made.locator("summary").click()

        def choose(text):
            sheet()
            with page.expect_file_chooser() as chooser:
                page.get_by_role("button", name="Choose a file").click()
            file = {"name": "Passwords.csv", "mimeType": "text/csv", "buffer": text.encode()}
            chooser.value.set_files(file)

        choose("hello")
        expect(status).to_have_text("No passwords can be read from this file")
        page.get_by_role("button", name="Passwords", exact=True).click()
        before = 3
        expect(page.locator(HERE_NOW)).to_have_count(before)
        choose(table)
        expect(page.get_by_role("heading", name="Import 23 items?")).to_be_visible()
        self.picture(page, "vault-import")
        page.get_by_role("button", name="Import", exact=True).click()
        expect(page.locator(HERE_NOW)).to_have_count(before + 23, timeout=20000)
        choose(table)
        expect(page.get_by_role("heading", name="Everything is in the vault already")).to_be_visible()
        page.get_by_role("button", name="Done").click()

        sheet()
        page.get_by_role("button", name="Export to a file").click()
        page.get_by_label("Kind of file").select_option("csv")
        page.get_by_label("Master password").fill("not the password")
        page.get_by_role("button", name="Export to a file").click()
        expect(status).to_have_text("The master password is wrong")
        page.get_by_label("Master password").fill(common.MASTER)
        self.picture(page, "vault-export")
        with page.expect_download() as download:
            page.get_by_role("button", name="Export to a file").click()
        made = pathlib.Path(download.value.path()).read_text("utf-8")
        assert "Site 7,https://s7.example,me,pw7," in made, made[:300]

    def classic(self):
        """The look without a material: groups instead of streets, and a card."""
        page = self.own("vault.html")
        expect(page.locator(HERE_NOW).first).to_be_attached()
        page.evaluate("homeVaultLook.choose('classic')")
        things = page.locator(".library .thing")
        expect(things.first).to_be_visible()
        assert page.locator(".town").count() == 0
        count = things.count()
        page.get_by_role("button", name="New group").click()
        page.get_by_label("Name of the group").fill("Money")
        page.get_by_role("button", name="Save", exact=True).click()
        money = page.get_by_role("region", name="Money")
        expect(money).to_contain_text("Nothing here yet")
        for name in ("Techcombank", "PayPal", "Shopee"):
            self.add(page, name, f"https://{name.lower()}.example", "one long password 7")
            page.get_by_label("Which group this is in").select_option(label="Money")
            expect(money.get_by_role("button", name=name)).to_be_visible()
        expect(page.locator(".detail")).to_contain_text("Same password as")
        self.picture(page, "classic-card")
        self.looks_of(page, "classic", "classic")
        # The arrow keys go from one to the next, and down to the next line.
        money.get_by_role("button", name="PayPal").click()
        page.keyboard.press("ArrowRight")
        expect(page.get_by_role("heading", name="Shopee", exact=True)).to_be_visible()
        expect(money.get_by_role("button", name="Shopee")).to_be_focused()
        page.keyboard.press("ArrowLeft")
        page.keyboard.press("ArrowDown")
        expect(money.locator("[aria-current]")).to_have_count(0)
        # What is dropped on a group moves there.
        rest = page.get_by_role("region", name="No group yet")
        rest.locator(".thing").first.drag_to(money)
        expect(money.locator(".thing")).to_have_count(4)
        page.get_by_role("searchbox").fill("techcom")
        expect(things).to_have_count(1)
        expect(page.get_by_role("heading", name="Techcombank", exact=True)).to_be_visible()
        page.get_by_role("searchbox").fill("")
        expect(things).to_have_count(count + 3)
        page.set_viewport_size({"width": 420, "height": 760})
        self.picture(page, "classic-narrow-card")
        page.get_by_role("button", name="Back").click()
        expect(money).to_be_visible()
        self.picture(page, "classic-narrow")
        page.set_viewport_size({"width": 1280, "height": 720})
        page.get_by_role("button", name="Edit group Money").click()
        self.picture(page, "classic-group")
        page.get_by_role("button", name="Remove group").click()
        page.get_by_role("button", name="Press again").click()
        expect(money).to_have_count(0)
        for name in ("Techcombank", "PayPal", "Shopee"):
            page.locator(".thing").filter(has_text=name).click()
            expect(page.get_by_role("heading", name=name, exact=True)).to_be_visible()
            page.locator(".detail").get_by_role("button", name="Delete", exact=True).click()
            page.get_by_role("button", name="Press again").click()
            expect(page.locator(".thing").filter(has_text=name)).to_have_count(0)
        # Back to a material, the town stands there again.
        page.evaluate("homeVaultLook.choose('porcelain')")
        expect(page.locator(HERE_NOW)).to_have_count(count)
        expect(page.locator(".town")).to_be_visible()
        page.close()

    def materials(self):
        page = self.own("vault.html")
        page.get_by_role("button", name="Account", exact=True).click()
        page.get_by_role("button", name="Appearance").click()
        self.looks(page, "settings")
        page.get_by_role("radio", name="Paper").check(force=True)
        worn = page.locator("html")
        expect(worn).to_have_attribute("data-material", "paper")
        page.reload()
        expect(worn).to_have_attribute("data-material", "paper")
        # A season ends, and the one from before is back.
        page.close()
        for day, kept in (("2026-12-24", "wool"), ("2027-01-07", "paper"), ("2027-02-06", "lacquer"), ("2027-02-14", "paper")):
            page = self.context.new_page()
            page.add_init_script("Date = class extends Date { constructor(...at) { super(...(at.length ? at : ['%sT12:00'])); } };" % day)
            page.goto(f"chrome-extension://{ID}/vault.html")
            if kept != "paper":
                page.evaluate("name => homeVaultLook.choose(name)", kept)
            expect(page.locator("html")).to_have_attribute("data-material", kept)
            page.close()
        page = self.own("vault.html")
        page.evaluate("homeVaultLook.choose('glass')")
        page.close()
        # The list in web pages wears it too.
        site = self.context.new_page()
        site.goto(self.site)
        site.get_by_role("button", name="accounts for this site").first.wait_for()
        assert site.evaluate("document.querySelector('home-vault').shadowRoot.querySelector('.all').className") == "all glass"
        site.close()

    def keyboard(self):
        page = self.own("vault.html")
        search = page.get_by_label("Search the vault")
        expect(search).to_be_focused()
        page.keyboard.type("LÓCAL")
        expect(page.locator("[data-item][aria-current]")).to_have_count(1)
        expect(page.locator(".field.first")).to_be_visible()
        page.keyboard.press("Enter")
        expect(page.get_by_role("status")).to_have_text("Copied")
        page.keyboard.press("Escape")
        expect(search).to_have_value("")
        page.close()

    def forgotten_password(self):
        page = self.own("vault.html")
        page.get_by_role("button", name="Account", exact=True).click()
        page.get_by_role("button", name="Add", exact=True).click()
        page.get_by_label("Mail address").fill("ann@example.com")
        self.picture(page, "vault-mail")
        page.get_by_role("button", name="Send a code").click()
        page.get_by_label("Code from the mail").fill(common.code_from(self.letters, "address"))
        page.get_by_role("button", name="Confirm").click()
        expect(page.get_by_role("status")).to_have_text("Saved")
        expect(page.get_by_text("ann@example.com", exact=True)).to_be_visible()
        page.get_by_role("button", name="Lock", exact=True).click()
        with self.context.expect_page() as found:
            page.get_by_role("button", name="Forgot the password").click()
        page.close()
        page = found.value
        expect(page.get_by_label("Account name")).to_have_value("ann")
        self.picture(page, "reset-ask")
        page.get_by_role("button", name="Mail me a code").click()
        page.get_by_label("Reset code").fill(common.code_from(self.letters, "reset code"))
        page.get_by_label("Recovery code").fill("ABCD")
        self.master = "another long password"
        page.get_by_label("New master password").fill(self.master)
        page.get_by_label("Master password again").fill(self.master)
        page.get_by_role("button", name="Change password").click()
        expect(page.get_by_role("alert")).to_have_text("The reset code or the recovery code is wrong")
        page.get_by_label("Recovery code").fill(self.recovery)
        self.picture(page, "reset")
        page.get_by_role("button", name="Change password").click()
        expect(page.locator(".code")).to_have_text(re.compile(r"^[A-Z2-7-]{30,}$"), timeout=20000)
        assert page.locator(".code").inner_text() != self.recovery
        page.get_by_role("button", name="I have stored it").click()
        expect(page.get_by_text("Home Vault is ready")).to_be_visible()
        page.close()
        assert self.tell({"type": "status"}) == {"by": "server", "state": "open"}

    def new_password(self):
        """Another device is logged out when the master password changes."""
        page = self.own("vault.html")
        page.set_viewport_size({"width": 1100, "height": 900})
        status = page.get_by_role("status")
        page.get_by_role("button", name="Account", exact=True).click()
        page.locator("summary").filter(has_text="Logged in devices").click()
        expect(page.get_by_text("This device", exact=True)).to_be_visible()
        self.picture(page, "devices")
        page.locator("summary").filter(has_text="Security").click()
        self.picture(page, "security")
        page.get_by_role("button", name="Change password").click()
        old, new, again = page.get_by_label("Current password"), page.get_by_label("New master password"), page.get_by_label("Master password again")
        new_master = "a third long password"
        old.fill("not the password")
        new.fill(new_master)
        again.fill(new_master)
        page.get_by_role("button", name="Change password").click()
        expect(status).to_have_text("The master password is wrong", timeout=20000)
        old.fill(self.master)
        page.get_by_role("button", name="Change password").click()
        expect(status).to_have_text("Saved", timeout=20000)
        self.master = new_master
        page.close()

    def two_steps(self):
        page = self.own("vault.html")
        page.set_viewport_size({"width": 1100, "height": 900})
        status = page.get_by_role("status")
        page.get_by_role("button", name="Account", exact=True).click()
        page.get_by_text("Two-step login").click()
        page.get_by_role("switch", name="Authenticator app").click()
        expect(page.get_by_role("img", name="QR code")).to_be_visible()
        secret = page.locator(".secret").inner_text().replace(" ", "")
        code = page.get_by_label("6-digit code")
        password = page.get_by_label("Master password")
        go = page.get_by_role("button", name="Turn on")
        code.fill("12345")
        password.fill(self.master)
        go.click()
        expect(status).to_have_text("The code is wrong or was used already", timeout=20000)
        code.fill(common.totp(secret, -1))
        password.fill("not the password")
        go.click()
        expect(status).to_have_text("The master password is wrong", timeout=20000)
        self.picture(page, "steps-totp")
        used = common.totp(secret, -1)
        code.fill(used)
        password.fill(self.master)
        go.click()
        backup = page.locator(".codes")
        expect(backup).to_be_visible(timeout=20000)
        backup_codes = backup.inner_text().split()
        assert len(backup_codes) == 10, backup_codes
        self.picture(page, "steps-codes")
        page.get_by_role("button", name="I have stored it").click()

        devtools, key = common.security_key(page)
        page.get_by_role("button", name="Add passkey").click()
        page.get_by_label("A name to know it by").fill("My YubiKey")
        page.get_by_label("Master password").fill(self.master)
        self.picture(page, "steps-passkey")
        page.get_by_role("button", name="Add passkey").click()
        expect(status).to_have_text("Saved", timeout=20000)
        expect(page.get_by_text("My YubiKey")).to_be_visible()
        page.get_by_role("switch", name="Code by mail").click()
        page.get_by_label("Master password").fill(self.master)
        page.get_by_role("button", name="Turn on").click()
        expect(page.get_by_role("switch", name="Code by mail")).to_be_checked(timeout=20000)
        expect(page.get_by_text("10 left. Each works once")).to_be_visible()
        time.sleep(3)
        self.picture(page, "steps-settings")
        held = devtools.send("WebAuthn.getCredentials", {"authenticatorId": key})["credentials"]

        # This passkey needs neither the name nor the password.
        expect(page.get_by_text("Opens the vault without the master password", exact=True)).to_be_visible()
        page.get_by_role("button", name="Lock", exact=True).click()
        page.get_by_role("button", name="Unlock with a passkey").click()
        expect(page.get_by_role("button", name="Lock", exact=True)).to_be_visible(timeout=20000)
        self.tell({"type": "forget"})
        page.goto(page.url.replace("vault.html", "setup.html"))
        page.get_by_label("Server address").fill(self.server)
        page.get_by_role("button", name="Log in with a passkey").click()
        expect(page.get_by_text("Home Vault is ready")).to_be_visible(timeout=20000)
        page.close()

        def start():
            self.tell({"type": "forget"})
            page = self.own("setup.html")
            page.get_by_label("Server address").fill(self.server)
            page.get_by_label("Account name").fill("ann")
            page.get_by_label("Master password").fill(self.master)
            page.get_by_role("button", name="Log in", exact=True).click()
            expect(page.get_by_role("heading", name="Confirm that it is you")).to_be_visible(timeout=20000)
            return page

        def ready(page):
            expect(page.get_by_text("Home Vault is ready")).to_be_visible(timeout=20000)
            page.close()
            assert self.tell({"type": "status"}) == {"by": "server", "state": "open"}

        page = start()
        self.picture(page, "second-totp")
        page.get_by_label("6-digit code").fill(used)
        page.get_by_role("button", name="Log in").click()
        expect(page.get_by_role("alert")).to_have_text("The code is wrong or was used already")
        page.get_by_label("6-digit code").fill(common.totp(secret, 1))
        page.get_by_role("button", name="Log in").click()
        ready(page)

        page = start()
        page.get_by_role("button", name="Code by mail").click()
        page.get_by_role("button", name="Send a code").click()
        page.get_by_label("6-digit code").fill(common.code_from(self.letters, "login code"))
        self.picture(page, "second-mail")
        page.get_by_role("button", name="Log in").click()
        ready(page)

        page = start()
        page.get_by_role("button", name="Backup code").click()
        page.get_by_label("Backup code").fill(backup_codes[0].lower())
        page.get_by_role("button", name="Log in").click()
        ready(page)

        page = start()
        devtools, key = common.security_key(page)
        for one in held:
            devtools.send("WebAuthn.addCredential", {"authenticatorId": key, "credential": one})
        page.get_by_role("button", name="Use a passkey").click()
        ready(page)

        # The page that the desktop app opens, with our own extension around.
        page = self.context.new_page()
        common.security_key(page)
        page.route("http://127.0.0.1:9/**", lambda route: route.fulfill(body="back"))
        page.goto(f"{self.server}/passkey#port=9&state=abc&make=1&user=YW5u&name=ann")
        self.picture(page, "passkey-page")
        page.get_by_role("button", name="Go on with a passkey").click()
        page.wait_for_url("http://127.0.0.1:9/?state=abc&code=*")
        page.close()

    def scan(self, popup):
        """The picture of the tab comes from here, because only a press on the
        button in the toolbar lets the extension take one."""
        for dark in (False, True):
            site = self.context.new_page()
            site.set_content(QR.replace("light", "dark" if dark else "light"))
            shot = base64.b64encode(site.screenshot()).decode()
            site.close()
            popup.evaluate("shot => (chrome.tabs.captureVisibleTab = async () => shot)", f"data:image/png;base64,{shot}")
            popup.get_by_role("button", name="Scan a 2FA QR code").click()
            expect(popup.get_by_text("Example:ann@example.com")).to_be_visible()
            self.picture(popup, "popup-scan")
            popup.get_by_role("button", name="Adds a 2FA code" if not dark else "Replaces its 2FA code").click()
            expect(popup.get_by_role("button", name="Copy one-time code")).to_be_visible()
        popup.evaluate("chrome.tabs.captureVisibleTab = async () => 'data:image/gif;base64,R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw=='")
        popup.get_by_role("button", name="Scan a 2FA QR code").click()
        expect(popup.get_by_text("No 2FA QR code found")).to_be_visible()

    def popup(self):
        page = self.own("popup.html")
        page.set_viewport_size({"width": 360, "height": 420})
        expect(page.get_by_label("Master password")).to_be_visible()
        self.picture(page, "popup-locked")
        page.get_by_label("Master password").fill(self.master)
        page.keyboard.press("Enter")
        expect(page.get_by_text("Nothing for this site yet")).to_be_visible(timeout=20000)
        self.picture(page, "popup-empty")
        # As if it were over the site.
        page.add_init_script(
            "const query = chrome.tabs.query; chrome.tabs.query = async () => [{ id: 1, url: %s }];" % json.dumps(self.site)
        )
        page.evaluate("import('./quiet.js').then((quiet) => quiet.setQuiet('localhost', true))")
        page.reload()
        expect(page.get_by_text("it does not ask to save new logins")).to_be_visible()
        self.picture(page, "popup-quiet")
        page.get_by_role("button", name="Ask again").click()
        expect(page.get_by_text("it does not ask to save new logins")).to_have_count(0)
        row = page.get_by_role("button", name="Fill in: ann@example.com")
        expect(row).to_be_visible()
        page.get_by_role("button", name="Copy password").click()
        expect(page.get_by_role("status")).to_have_text("Copied")
        self.picture(page, "popup")
        page.set_viewport_size({"width": 360, "height": 520})
        self.looks(page, "popup")
        self.scan(page)
        page.get_by_role("button", name="Log out").click()
        page.get_by_role("button", name="Press again").click()
        expect(page.get_by_text("Home Vault is not set up yet")).to_be_visible()
        page.close()


def main():
    pictures = sys.argv[1] if len(sys.argv) > 1 else None
    scheme = os.environ.get("HOME_VAULT_SCHEME", "light")
    lang = os.environ.get("HOME_VAULT_LANG", "en-US")
    with tempfile.TemporaryDirectory() as folder, sync_playwright() as playwright:
        mail = common.serve_mail()
        running, server, invite = common.serve_vault(folder, mail)
        context = playwright.chromium.launch_persistent_context(
            f"{folder}/profile",
            channel="chromium",
            locale=lang,
            color_scheme=scheme,
            args=[f"--disable-extensions-except={EXTENSION}", f"--load-extension={EXTENSION}"],
        )
        context.set_default_timeout(15000)
        try:
            if not context.service_workers:
                context.wait_for_event("serviceworker")
            test = Test(context, common.serve_site(), pictures)
            test.letters = mail.letters
            test.server = server
            test.set_up(server, invite)
            for step in (
                test.same_keys_as_the_app,
                test.save_quick_login,
                test.leave_a_site_alone,
                test.save_login,
                lambda: test.fill_login("/"),
                lambda: test.fill_login("/strict"),
                test.fill_with_keys,
                test.fill_code,
                test.passkeys,
                test.other_sites_get_nothing,
                test.vault_page,
                test.make_password_on_a_site,
                test.classic,
                test.agents_that_wait,
                test.keyboard,
                test.materials,
                test.forgotten_password,
                test.new_password,
                test.two_steps,
                test.stays_unlocked,
                test.popup,
            ):
                step()
        finally:
            context.close()
            running.terminate()
    print("ok")


if __name__ == "__main__":
    main()
