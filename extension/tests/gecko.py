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
import sys
import tempfile
import time

from selenium import webdriver
from selenium.webdriver.common.by import By
from selenium.webdriver.support.ui import WebDriverWait

import common

PACKAGE = pathlib.Path(__file__).resolve().parent.parent / "dist" / "home-vault-gecko.zip"
UUID = "5d3ad9f6-1b7e-4f0e-9c1c-4d6f0f5a7b11"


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

    def button(self, words, root=None):
        """Looks for it as people do, by what it says."""

        def find():
            for one in (root or self.driver).find_elements(By.CSS_SELECTOR, "button"):
                if words in f"{one.text} {one.get_attribute('aria-label')}" and one.is_displayed():
                    return one

        return self.until(words, find)

    def field(self, label):
        path = f"//label[normalize-space(text())='{label}']/*[self::input or self::textarea]"
        return self.until(label, lambda: self.driver.find_element(By.XPATH, path))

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
        find = lambda: words in self.ours().find_element(By.CSS_SELECTOR, ".status").text
        self.until(words, find)

    def out(self):
        return self.until("a result", lambda: self.driver.find_element(By.ID, "out").text)

    def set_up(self, server, invite):
        # The extension opens this page by itself. A test may not go there.
        self.until("the first page", self.first_page)
        self.button("Create a new account").click()
        for label, value in {
            "Server address": server,
            "Invite code": invite,
            "Account name": "ann",
            "Master password": common.MASTER,
            "Master password again": common.MASTER,
        }.items():
            self.field(label).send_keys(value)
        self.button("Create account").click()
        self.button("I have stored it").click()
        self.until("ready", lambda: "Home Vault is ready" in self.driver.page_source)

    def first_page(self):
        for window in self.driver.window_handles:
            self.driver.switch_to.window(window)
            if self.driver.current_url == f"moz-extension://{UUID}/setup.html":
                return True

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
        page = self.driver.current_window_handle
        before = set(self.driver.window_handles)
        self.driver.execute_script(script)
        window = self.until("the window", lambda: (set(self.driver.window_handles) - before).pop())
        self.driver.switch_to.window(window)
        self.button(words).click()
        self.driver.switch_to.window(page)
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

    def rests(self):
        """Firefox stops the extension when it has nothing to do."""
        self.driver.get("about:blank")
        time.sleep(3)
        self.fill_login("/")


def main():
    options = webdriver.FirefoxOptions()
    options.add_argument("-headless")
    options.set_preference("intl.locale.requested", "en-US")
    options.set_preference("extensions.webextensions.uuids", json.dumps({"home-vault@cino.pw": UUID}))
    options.set_preference("extensions.background.idle.timeout", 1000)
    with tempfile.TemporaryDirectory() as folder:
        running, server, invite = common.serve_vault(folder)
        driver = webdriver.Firefox(options=options)
        print(driver.capabilities["browserVersion"])
        try:
            package = pathlib.Path(folder) / "home-vault.xpi"
            package.write_bytes(PACKAGE.read_bytes())
            driver.install_addon(str(package), temporary=True)
            test = Test(driver, common.serve_site())
            test.set_up(server, invite)
            test.save_login()
            test.fill_login("/")
            test.fill_login("/strict")
            test.passkeys()
            test.rests()
        except Exception:
            for window in driver.window_handles:
                driver.switch_to.window(window)
                print(driver.current_url, driver.page_source[:3000], file=sys.stderr)
            raise
        finally:
            driver.quit()
            running.terminate()
    print("ok")


if __name__ == "__main__":
    main()
