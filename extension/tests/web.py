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
        page.get_by_role("button", name="Unlock").click()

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
            kept = page.evaluate("JSON.stringify([{...localStorage}, {...sessionStorage}])")
            assert "key" not in kept.lower(), kept
            page.reload()
            expect(page.get_by_role("heading", name="Your vault is locked")).to_be_visible()
            picture(page, "locked")
            page.get_by_label("Master password").fill("not the password")
            page.get_by_role("button", name="Unlock").click()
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
            page.locator("summary").nth(1).click()
            assert page.get_by_text("Anyone who can use this browser").count() == 0
            picture(page, "account")

            # A phone, which is another device.
            phone = browser.new_context(**{**play.devices["Pixel 7"], "locale": "vi-VN"})
            small = phone.new_page()
            watch(small, troubles)
            small.goto(url)
            picture(small, "phone-login")
            small.get_by_label("Tên tài khoản").fill("cino")
            small.get_by_label("Mật khẩu chính").fill(common.MASTER)
            small.get_by_role("button", name="Đăng nhập").click()
            expect(small.locator(HERE_NOW)).to_have_count(1, timeout=60000)
            picture(small, "phone-town")
            # What is too wide makes a phone show everything smaller.
            assert small.evaluate("innerWidth") == small.viewport_size["width"]
            small.locator(HERE_NOW).first.click()
            expect(small.get_by_role("heading", name="GitHub")).to_be_visible()
            picture(small, "phone-house")
            assert small.evaluate("innerWidth") == small.viewport_size["width"]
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
