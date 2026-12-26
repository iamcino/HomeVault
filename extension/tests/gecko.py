#!/usr/bin/env python3
"""The extension in a real Firefox, against a real server.

    python3 extension/pack.py
    cargo build -p vault-server
    python3 extension/tests/gecko.py

Needs Selenium for Python, Firefox and geckodriver. What does not depend on
the browser is in chromium.py.
"""

import json
import pathlib
import re
import shutil
import sys
import tempfile
import time

from selenium import webdriver
from selenium.common.exceptions import TimeoutException
from selenium.webdriver.common.by import By
from selenium.webdriver.support.ui import WebDriverWait

import common

HERE = pathlib.Path(__file__).resolve().parent
EXTENSION = HERE.parent / "dist" / "gecko"


def package(folder):
    """The extension, and a way for the test to reach its own pages."""
    made = pathlib.Path(folder) / "extension"
    shutil.copytree(EXTENSION, made)
    shutil.copytree(HERE / "bridge", made / "bridge")
    manifest = json.loads((made / "manifest.json").read_text("utf-8"))
    manifest["background"]["scripts"].append("bridge/background.js")
    manifest["content_scripts"].append({"matches": ["http://localhost/*"], "js": ["bridge/page.js"]})
    (made / "manifest.json").write_text(json.dumps(manifest), "utf-8")
    return shutil.make_archive(str(made), "zip", made)


class Test:
    def __init__(self, driver, site):
        self.driver = driver
        self.site = site

    def until(self, what, find, seconds=20):
        def look(_):
            try:
                return find()
            except Exception:
                return False

        return WebDriverWait(self.driver, seconds, 0.1).until(look, f"never came: {what}")

    def ask(self, page, act, **more):
        """Does something in a page of the extension. Gives None until it is there."""
        return self.driver.execute_async_script(
            """
            const [asks, done] = arguments;
            const number = Math.random();
            addEventListener("message", function answer({ data }) {
              if (data?.number !== number || !("testAnswer" in data)) return;
              removeEventListener("message", answer);
              done(data.testAnswer);
            });
            postMessage({ testAsks: asks, number }, "*");
            """,
            {"page": page, "act": act, **more},
        )

    def press(self, page, words):
        self.until(words, lambda: self.ask(page, "press", words=words))

    def ours(self):
        """What the extension put into the page."""
        return self.driver.find_element(By.CSS_SELECTOR, "home-vault").shadow_root

    def in_page(self, words):
        self.until("the extension", self.ours)
        found = self.until(words, lambda: self.button_in_page(words))
        # The list does not take a press before people could see it.
        time.sleep(0.5)
        found.click()

    def button_in_page(self, words):
        for one in self.ours().find_elements(By.CSS_SELECTOR, "button"):
            if words in f"{one.text} {one.get_attribute('aria-label')}":
                return one

    def said(self, words):
        """It goes away after a while, so a failure tells what was there."""
        seen = set()

        def find():
            seen.add(self.ours().find_element(By.CSS_SELECTOR, ".status").text)
            return any(words in one for one in seen)

        try:
            self.until(words, find)
        except TimeoutException:
            raise AssertionError(f"said {seen} instead of {words}") from None

    def out(self):
        return self.until("a result", lambda: self.driver.find_element(By.ID, "out").text)

    def set_up(self, server, invite):
        self.server = server
        self.driver.get(self.site)
        # The extension opened this page by itself.
        self.press("setup.html", "Create a new account")
        for label, value in {
            "Server address": server,
            "Invite code": invite,
            "Account name": "ann",
            "Master password": common.MASTER,
            "Master password again": common.MASTER,
        }.items():
            self.until(label, lambda: self.ask("setup.html", "fill", label=label, value=value))
        self.press("setup.html", "Create account")
        self.press("setup.html", "I have stored it")
        self.until("ready", lambda: "Home Vault is ready" in self.ask("setup.html", "text"))

    def save_login(self):
        self.driver.get(self.site)
        self.driver.find_element(By.NAME, "user").send_keys("ann@example.com")
        self.driver.find_element(By.NAME, "password").send_keys("first password")
        self.driver.find_element(By.CSS_SELECTOR, "#login button").click()
        self.until("the next page", lambda: "/welcome" in self.driver.current_url)
        self.in_page("Save")
        self.said("Home Vault: Saved")

    def fill_login(self, path):
        self.driver.get(self.site + path)
        self.in_page("accounts for this site")
        self.in_page("ann@example.com")
        self.said("Filled in")
        password = self.driver.find_element(By.NAME, "password")
        assert password.get_property("value") == "first password"

    def in_window(self, script, words):
        self.driver.execute_script(script)
        self.press("confirm.html", words)
        return self.out()

    def passkeys(self):
        self.driver.get(self.site)
        made = self.in_window("start(create())", "Create passkey")
        assert made.startswith("done"), made
        got = self.in_window("start(login())", "Log in")
        assert got == 'done "right"', got
        self.driver.execute_script("start(login({mediation: 'conditional'}))")
        time.sleep(0.5)
        self.in_page("accounts for this site")
        self.in_page("Passkey")
        assert self.out() == 'done "right"', self.out()

    def vault_page(self):
        self.driver.get(self.site)
        self.until("the test's part", lambda: self.ask("vault.html", "open"))
        self.press("vault.html", "Add item")
        for label, value in {"Name": "Router", "User name": "admin", "Password": "hunter2"}.items():
            self.until(label, lambda: self.ask("vault.html", "fill", label=label, value=value))
        self.press("vault.html", "Save")
        self.until("a painted house", lambda: self.ask("vault.html", "painted"))
        # Not "Show as a cabinet", which is there before the item is.
        self.until("Show", lambda: self.ask("vault.html", "press", words="Show", exact=True))
        self.until("the password", lambda: "hunter2" in self.ask("vault.html", "text"))
        self.press("vault.html", "Agents")
        self.until("agents", lambda: "No agents yet" in self.ask("vault.html", "text"))

    def second_step(self):
        """The extension rests while someone looks for their code."""
        fill = lambda page, label, value: self.until(label, lambda: self.ask(page, "fill", label=label, value=value))
        shows = lambda page, find: self.until(find, lambda: re.search(find, self.ask(page, "text") or ""))
        self.press("vault.html", "Account")
        self.press("vault.html", "Two-step login")
        self.press("vault.html", "Authenticator app")
        secret = shows("vault.html", r"(?:[A-Z2-7]{4} ){4,}[A-Z2-7]{1,4}").group().replace(" ", "")
        fill("vault.html", "6-digit code", common.totp(secret, -1))
        fill("vault.html", "Master password", common.MASTER)
        self.press("vault.html", "Turn on")
        self.press("vault.html", "I have stored it")
        shows("vault.html", "10 left")
        self.ask("vault.html", "tell", message={"type": "forget"})
        time.sleep(1)
        self.ask("setup.html", "reload")
        for label, value in {"Server address": self.server, "Account name": "ann", "Master password": common.MASTER}.items():
            fill("setup.html", label, value)
        self.press("setup.html", "Log in")
        shows("setup.html", "Confirm that it is you")
        time.sleep(3)
        fill("setup.html", "6-digit code", common.totp(secret, 1))
        self.press("setup.html", "Log in")
        shows("setup.html", "Home Vault is ready")

    def rests(self):
        """Firefox stops the extension when it has nothing to do."""
        self.driver.get("about:blank")
        time.sleep(3)
        self.fill_login("/")


def main():
    options = webdriver.FirefoxOptions()
    options.add_argument("-headless")
    options.set_preference("intl.locale.requested", "en-US")
    options.set_preference("extensions.background.idle.timeout", 1000)
    with tempfile.TemporaryDirectory() as folder:
        running, server, invite = common.serve_vault(folder, common.serve_mail())
        driver = webdriver.Firefox(options=options)
        print(driver.capabilities["browserVersion"])
        try:
            driver.install_addon(package(folder), temporary=True)
            test = Test(driver, common.serve_site())
            test.set_up(server, invite)
            test.save_login()
            test.fill_login("/")
            test.fill_login("/strict")
            test.passkeys()
            test.vault_page()
            test.second_step()
            test.rests()
        except Exception:
            shown = "return [...document.querySelector('home-vault')?.shadowRoot.querySelectorAll('.all > *') ?? []].map(one => one.outerHTML)"
            print(driver.current_url, driver.execute_script(shown), file=sys.stderr)
            for page in ("setup.html", "confirm.html", "vault.html"):
                print(page, test.ask(page, "text"), file=sys.stderr)
            raise
        finally:
            driver.quit()
            running.terminate()
    print("ok")


if __name__ == "__main__":
    main()
