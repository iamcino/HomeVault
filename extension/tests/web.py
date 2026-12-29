#!/usr/bin/env python3
"""The vault that the server shows in a browser without the extension, on a
computer and on a phone.

    python3 extension/pack.py
    HOME_VAULT_WEB_FILES=extension/dist/web cargo build -p vault-server
    python3 extension/tests/web.py [folder for pictures]

Needs Playwright for Python with its Chromium.
"""

import os
import subprocess
import sys
import tempfile
import urllib.request

from playwright.sync_api import expect, sync_playwright

import common

HERE_NOW = "[data-item]:not([inert])"


def watch(page, troubles):
    """What the rules of the page forbid shows up in its console."""
    page.on("pageerror", lambda why: troubles.append(str(why)))
    page.on("console", lambda said: said.type == "error" and troubles.append(said.text))


def main(folder, pictures):
    mail = common.serve_mail()
    server, url, invite = common.serve_vault(folder, mail)
    troubles = []

    def picture(page, name):
        if pictures:
            page.wait_for_timeout(1200)
            page.screenshot(path=f"{pictures}/web-{name}.png")

    def unlock(page):
        page.get_by_label("Master password").fill(common.MASTER)
        page.get_by_role("button", name="Unlock", exact=True).click()

    try:
        with sync_playwright() as play:
            browser = play.chromium.launch()
            context = browser.new_context(locale="en-US", viewport={"width": 1200, "height": 760})
            page = context.new_page()
            watch(page, troubles)

            # A new account, right where the server is.
            page.goto(url)
            expect(page).to_have_url(f"{url}/web/")
            expect(page.get_by_role("heading", name="Log in to Home Vault")).to_be_visible()
            assert page.get_by_label("Server").count() == 0, "asks for the server it came from"
            picture(page, "login")
            page.get_by_role("button", name="Create a new account").click()
            page.get_by_label("Invite code").fill(invite)
            page.get_by_label("Account name").fill("cino")
            page.get_by_label("Master password", exact=True).fill(common.MASTER)
            page.get_by_label("Master password again").fill(common.MASTER)
            page.get_by_role("button", name="Create account").click()
            expect(page.locator("output.code")).to_be_visible(timeout=60000)
            recovery = page.locator("output.code").inner_text()
            page.get_by_role("button", name="I have stored it").click()

            # An item, made and read.
            page.get_by_role("button", name="Add item").first.click()
            page.get_by_label("Name", exact=True).fill("GitHub")
            page.get_by_label("User name").fill("cino@example.com")
            page.get_by_label("Password", exact=True).fill("first-Pass-1")
            page.get_by_role("button", name="Save", exact=True).click()
            expect(page.locator(HERE_NOW)).to_have_count(1)
            expect(page.get_by_role("heading", name="GitHub")).to_be_visible()
            picture(page, "house")
            assert page.locator(".detail").get_by_text("first-Pass-1").count() == 0, "a secret is shown unasked"
            page.locator(".detail").get_by_role("button", name="Show", exact=True).first.click()
            expect(page.get_by_text("first-Pass-1")).to_be_visible()

            # Loaded again it is locked, and nothing that opens it was kept.
            assert page.evaluate("Object.keys(localStorage).length + Object.keys(sessionStorage).length") == 1
            assert page.evaluate("indexedDB.databases().then((all) => all.length)") == 0, "the vault is on the disk"
            page.reload()
            expect(page.get_by_role("heading", name="Your vault is locked")).to_be_visible()
            picture(page, "locked")
            page.get_by_label("Master password").fill("not the password")
            page.get_by_role("button", name="Unlock", exact=True).click()
            expect(page.get_by_role("alert")).not_to_be_empty(timeout=60000)
            unlock(page)
            expect(page.locator(HERE_NOW)).to_have_count(1, timeout=60000)

            # The way to a new password and back.
            page.get_by_role("button", name="Lock").click()
            page.get_by_role("button", name="Forgot the password").click()
            page.get_by_role("button", name="Back").click()
            unlock(page)
            expect(page.locator(HERE_NOW)).to_have_count(1, timeout=60000)

            # The account. What only an extension can do is not offered.
            page.get_by_role("button", name="Account").click()
            expect(page.locator(".sheets")).to_contain_text("cino")
            page.locator("summary").filter(has_text="Security").click()
            assert page.get_by_text("Anyone who can use this browser").count() == 0
            picture(page, "account")

            # Dark and Vietnamese, without a lock in between.
            page.get_by_role("button", name="Appearance").click()
            ground = "getComputedStyle(document.body).getPropertyValue('--ink')"
            light = page.evaluate(ground)
            page.get_by_role("radio", name="Dark").check()
            assert page.evaluate(ground) != light
            picture(page, "dark")
            page.get_by_role("radio", name="Tiếng Việt").check()
            expect(page.get_by_role("heading", name="Tài khoản")).to_be_visible()
            assert page.locator(".top").count() < 2
            picture(page, "vietnamese")
            page.get_by_role("button", name="Giao diện").click()
            page.get_by_role("radio", name="Theo máy").check()
            assert page.evaluate(ground) == light
            page.get_by_role("radio", name="English").check()
            expect(page.get_by_role("heading", name="Account")).to_be_visible()

            # An agent, and the message that tells it how to connect.
            page.get_by_role("button", name="Agents", exact=True).click()
            page.get_by_label("Agent name").fill("Muse")
            page.get_by_role("button", name="Add agent").click()
            letter = page.locator(".told p")
            expect(letter).to_contain_text(f"hv agent join --server {url}\nSetup code: ", timeout=20000)
            picture(page, "agent")
            code = letter.inner_text().split("Setup code: ")[1].split()[0]
            join = [common.HV, "--password-stdin", "agent", "join", "--server", url]
            machine = {**os.environ, "HOME_VAULT_HOME": f"{folder}/muse"}
            joined = subprocess.run(join, env=machine, input=f"{code}\n", check=True, capture_output=True, text=True)
            assert "HV_AGENT=" in joined.stdout, joined
            page.get_by_role("button", name="Account").click()

            # The look without a material, which has a layout of its own.
            page.get_by_role("button", name="Appearance").click()
            page.get_by_role("radio", name="Classic").check(force=True)
            picture(page, "classic-account")
            page.get_by_role("button", name="Passwords").click()
            page.get_by_role("button", name="GitHub").click()
            expect(page.get_by_role("heading", name="GitHub")).to_be_visible()
            page.get_by_role("button", name="Add", exact=True).click()
            page.get_by_role("button", name="Let an agent use it").click()
            page.get_by_role("combobox", name="Muse").select_option(index=1)
            picture(page, "classic")
            # What an agent may use is found from its page.
            page.get_by_role("button", name="Agents", exact=True).click()
            picture(page, "classic-agents")
            page.get_by_role("button", name="Items it may use: 1").click()
            expect(page.locator(".thing")).to_have_count(1)
            picture(page, "classic-agent")
            page.get_by_role("button", name="Show all").click()
            expect(page.locator(".only")).to_have_count(0)
            page.get_by_role("button", name="Account").click()
            page.get_by_role("button", name="Appearance").click()
            page.get_by_role("radio", name="Porcelain").check(force=True)
            page.keyboard.press("Escape")

            # A phone, which is another device.
            phone = browser.new_context(**{**play.devices["Pixel 7"], "locale": "vi-VN"})
            small = phone.new_page()
            watch(small, troubles)
            small.goto(url)
            picture(small, "phone-login")
            small.get_by_role("button", name="Giao diện").click()
            picture(small, "phone-look")
            assert small.evaluate("innerWidth") == small.viewport_size["width"]
            small.get_by_role("button", name="Giao diện").click()
            small.get_by_label("Tên tài khoản").fill("cino")
            small.get_by_label("Mật khẩu chính").fill(common.MASTER)
            small.get_by_role("button", name="Đăng nhập", exact=True).click()
            expect(small.locator(HERE_NOW)).to_have_count(1, timeout=60000)
            picture(small, "phone-town")
            # What is too wide makes a phone show everything smaller.
            assert small.evaluate("innerWidth") == small.viewport_size["width"]
            small.locator(HERE_NOW).first.click()
            expect(small.get_by_role("heading", name="GitHub")).to_be_visible()
            picture(small, "phone-house")
            assert small.evaluate("innerWidth") == small.viewport_size["width"]
            small.evaluate("homeVaultLook.choose('classic')")
            picture(small, "phone-classic-card")
            small.get_by_role("button", name="Quay lại").click()
            expect(small.locator(".thing")).to_be_visible()
            picture(small, "phone-classic")
            assert small.evaluate("innerWidth") == small.viewport_size["width"]

            # Two-step login, and a passkey that opens the vault by itself.
            status = page.get_by_role("status")
            page.locator("summary").nth(0).click()
            page.get_by_role("button", name="Add", exact=True).first.click()
            page.get_by_label("Mail address").fill("cino@example.com")
            page.get_by_role("button", name="Send a code").click()
            page.get_by_label("Code from the mail").fill(common.code_from(mail.letters, "email address"))
            page.get_by_role("button", name="Confirm").click()
            expect(status).to_have_text("Saved", timeout=20000)
            page.get_by_text("Two-step login").click()
            page.get_by_role("switch", name="Authenticator app").click()
            secret = page.locator(".secret").inner_text().replace(" ", "")
            page.get_by_label("6-digit code").fill(common.totp(secret, -1))
            page.get_by_label("Master password").fill(common.MASTER)
            page.get_by_role("button", name="Turn on").click()
            expect(page.locator(".codes")).to_be_visible(timeout=20000)
            page.get_by_role("button", name="I have stored it").click()
            common.security_key(page)
            page.get_by_role("button", name="Add passkey").click()
            page.get_by_label("A name to know it by").fill("My phone")
            page.get_by_label("Master password").fill(common.MASTER)
            page.get_by_role("button", name="Add passkey").click()
            expect(status).to_have_text("Saved", timeout=20000)
            expect(page.get_by_text("Opens the vault without the master password", exact=True)).to_be_visible()
            picture(page, "passkeys")

            page.get_by_role("button", name="Lock").click()
            page.get_by_role("button", name="Unlock with a passkey").click()
            expect(page.locator(HERE_NOW)).to_have_count(1, timeout=20000)
            page.reload()
            expect(page.get_by_role("button", name="Unlock with a passkey")).to_be_visible()
            picture(page, "locked-passkey")
            page.get_by_role("button", name="Unlock with a passkey").click()
            expect(page.locator(HERE_NOW)).to_have_count(1, timeout=20000)

            def elsewhere(password=None, remember=False):
                """A browser that was never here."""
                new = browser.new_context(locale="en-US").new_page()
                watch(new, troubles)
                new.goto(url)
                if remember:
                    new.get_by_role("checkbox", name="Remember this browser").check()
                if password:
                    new.get_by_label("Account name").fill("cino")
                    new.get_by_label("Master password").fill(password)
                    new.get_by_role("button", name="Log in", exact=True).click()
                return new

            # In another tab, as after closing this one, there is no login. With
            # nothing but the passkey.
            tab = page.context.new_page()
            tab.goto(url)
            expect(tab.get_by_role("heading", name="Log in to Home Vault")).to_be_visible()
            tab.close()
            page.get_by_role("button", name="Account").click()
            page.locator("summary").filter(has_text="Devices").click()
            page.get_by_role("button", name="Log out", exact=True).click()
            page.get_by_role("button", name="Press again to be sure").click()
            expect(page.get_by_role("heading", name="Log in to Home Vault")).to_be_visible()
            picture(page, "login-passkey")
            page.get_by_role("button", name="Log in with a passkey").click()
            expect(page.locator(HERE_NOW)).to_have_count(1, timeout=20000)

            # With the password it takes the second step.
            other = elsewhere(common.MASTER, remember=True)
            other.get_by_label("6-digit code").fill(common.totp(secret, 1))
            picture(other, "second")
            other.get_by_role("button", name="Log in", exact=True).click()
            expect(other.locator(HERE_NOW)).to_have_count(1, timeout=60000)

            # Asked to remember, it only wants the password the next time.
            again = other.context.new_page()
            again.goto(url)
            other.close()
            unlock(again)
            expect(again.locator(HERE_NOW)).to_have_count(1, timeout=60000)
            again.get_by_role("button", name="Lock").click()
            again.get_by_role("button", name="Log out").click()
            expect(again.get_by_role("heading", name="Log in to Home Vault")).to_be_visible()
            again.context.close()

            # A forgotten password: the code from the mail and the recovery code.
            other = elsewhere()
            other.get_by_role("button", name="Forgot the password").click()
            other.get_by_label("Account name").fill("cino")
            other.get_by_role("button", name="Mail me a code").click()
            other.get_by_label("Reset code").fill(common.code_from(mail.letters, "reset code"))
            other.get_by_label("Recovery code").fill(recovery)
            other.get_by_label("New master password").fill("a new long password")
            other.get_by_label("Master password again").fill("a new long password")
            picture(other, "reset")
            other.get_by_role("button", name="Change password").click()
            expect(other.locator("output.code")).to_be_visible(timeout=60000)
            assert other.locator("output.code").inner_text() != recovery
            other.context.close()
            assert not troubles, troubles
            browser.close()

        # Turned off, only a few words are left.
        port = common.free_port()
        env = {**os.environ, "HOME_VAULT_DATA": f"{folder}/off", "HOME_VAULT_ADDR": f"127.0.0.1:{port}", "HOME_VAULT_WEB": "0"}
        off = subprocess.Popen([common.SERVER], env=env, stdout=subprocess.PIPE, text=True)
        try:
            while "Listening" not in off.stdout.readline():
                pass
            with urllib.request.urlopen(f"http://127.0.0.1:{port}/") as answer:
                assert "extension" in answer.read().decode()
        finally:
            off.kill()
    finally:
        server.kill()
    print("the vault opens in a browser, on a computer and on a phone")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        main(folder, sys.argv[1] if len(sys.argv) > 1 else None)
