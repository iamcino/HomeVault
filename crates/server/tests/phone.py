"""A phone answers agents: the real server, `hv` and the page for phones in
Chromium. Needs Playwright, and `cargo build -p vault-server -p vault-cli`.

    python3 crates/server/tests/phone.py [folder for pictures]
"""

import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import time
import urllib.request

from playwright.sync_api import expect, sync_playwright

ROOT = pathlib.Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "extension" / "tests"))
import common  # noqa: E402

CODE = "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567"


class Test:
    def __init__(self, folder, browser, url, invite, pictures):
        self.home, self.url, self.pictures = f"{folder}/home", url, pictures
        phone = {"viewport": {"width": 390, "height": 844}, "is_mobile": True, "has_touch": True, "device_scale_factor": 2, "locale": "en-US"}
        agent = "Mozilla/5.0 (Linux; Android 16; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Mobile Safari/537.36"
        self.context = browser.new_context(**phone, user_agent=agent)
        self.page = self.context.new_page()
        self.wrong = []
        self.page.on("pageerror", lambda error: self.wrong.append(str(error)))
        # What a status like 404 means is said on the page.
        noise = "Failed to load resource"
        self.page.on("console", lambda one: one.type == "error" and noise not in one.text and self.wrong.append(one.text))
        self.owner("register", "--name", "ann", "--invite", invite, "--server", url)
        self.owner("add", "GitHub", "--username", "ann", words=["s3cret"])
        self.owner("add", "Bank", "--username", "ann", words=["other"])
        # An agent that comes after the phone gets its key as well.
        self.early = self.agent("claude-code")

    def hv(self, *args, **more):
        env = {**os.environ, "HOME_VAULT_HOME": self.home}
        return subprocess.Popen([common.HV, *args], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, env=env | more.pop("env", {}), **more)

    def owner(self, *args, words=()):
        running = self.hv(*args, "--password-stdin", stdin=subprocess.PIPE)
        out, why = running.communicate("\n".join([common.MASTER, *words]) + "\n", timeout=60)
        assert running.returncode == 0, why
        return out

    def agent(self, name):
        ticket = re.search(r"HV_AGENT=(\S+)", self.owner("agent", "add", name)).group(1)
        for item in ("GitHub", "Bank"):
            self.owner("share", item, name)
        return ticket

    def ask(self, ticket, *args):
        return self.hv(*args, env={"HV_AGENT": ticket})

    def use(self, ticket, item="GitHub"):
        return self.ask(ticket, "run", "--purpose", f"Look at {item}", "--env", f"X=hv://{item}/password", "--", "sh", "-c", "echo got $X")

    def picture(self, name):
        if self.pictures:
            self.page.wait_for_timeout(300)
            self.page.screenshot(path=f"{self.pictures}/{name}.png", full_page=True)

    def heading(self, words):
        expect(self.page.get_by_role("heading", name=words)).to_be_visible(timeout=20000)

    def press(self, name):
        self.page.get_by_role("button", name=name, exact=True).click()

    def same_keys_as_the_server(self):
        self.page.goto(f"{self.url}/phone")
        self.heading("Answer agents from here")
        keys = self.page.evaluate("""async code => {
            const { bytesOfCode, secretOf, keyFor, proofOf } = homeVault;
            const hex = (bytes) => [...new Uint8Array(bytes)].map(byte => byte.toString(16).padStart(2, "0")).join("");
            const secret = await secretOf(bytesOfCode(code));
            const key = await keyFor(secret, "01010101-0101-0101-0101-010101010101", true);
            return [hex(await crypto.subtle.exportKey("raw", key)), hex(await proofOf(secret))];
        }""", CODE)
        assert keys == [
            "20bb8ca237da87ad5524f718db7fb1c80aebd308568dcb6574da824fc4fc8d21",
            "13aac391da252fad5e7abc19c5afdb5a3dac07afca1188407b428ed0638d023a",
        ], keys

    def is_paired(self):
        pairing = self.hv("phone", "add", "--password-stdin", stdin=subprocess.PIPE)
        pairing.stdin.write(common.MASTER + "\n")
        pairing.stdin.flush()
        for line in pairing.stdout:
            if found := re.search(r"http\S+/phone#\S+", line):
                break
        self.page.goto(found.group())
        expect(self.page.get_by_label("Name of this phone")).to_have_value("Android")
        self.picture("pair")
        self.page.get_by_label("Name of this phone").fill("Pixel")
        self.press("Pair this phone")
        self.heading("Nobody is waiting")
        assert "#" not in self.page.url
        assert "Pixel is paired" in pairing.communicate(timeout=30)[0]
        self.picture("quiet")
        # The code is worth nothing now.
        other = self.context.browser.new_context(locale="en-US").new_page()
        other.goto(found.group())
        other.get_by_label("Name of this phone").fill("Thief")
        other.get_by_role("button", name="Pair this phone").click()
        expect(other.get_by_role("status")).to_contain_text("The code was used")
        other.context.close()
        self.late = self.agent("open code")
        assert "Pixel" in self.owner("phone", "list")

    def says_no_and_yes(self):
        asked = self.use(self.early)
        self.heading("An agent is at the door")
        card = self.page.locator("form.ask")
        expect(card).to_contain_text("Claude Code wants to use")
        expect(card).to_contain_text("GitHub")
        expect(card).to_contain_text("Look at GitHub")
        assert "s3cret" not in self.page.content()
        self.picture("asked")
        self.press("Refuse")
        self.heading("Nobody is waiting")
        assert "the owner said no" in asked.communicate(timeout=30)[1]

        asked = self.use(self.early)
        self.heading("An agent is at the door")
        self.press("Allow")
        out, why = asked.communicate(timeout=30)
        assert "got" in out, why
        # That was for once.
        asked = self.use(self.early)
        self.heading("An agent is at the door")
        self.page.get_by_label("Another time").check(force=True)
        self.press("Allow")
        expect(self.page.get_by_role("status")).to_contain_text("Type a number")
        self.page.get_by_label("How long").fill("2")
        self.page.get_by_label("Unit").select_option(label="hours")
        self.picture("time")
        self.press("Allow")
        assert "got" in asked.communicate(timeout=30)[0]
        assert "got" in self.use(self.early).communicate(timeout=30)[0], "it asked again"
        assert "GitHub" in self.owner("plans")

    def two_at_once(self):
        first, second = self.use(self.late, "Bank"), self.use(self.early, "Bank")
        self.heading("2 agents are waiting")
        self.picture("two")
        card = self.page.locator("form.ask").filter(has_text=re.compile("Open ?Code"))
        card.get_by_label("Until I stop it").check(force=True)
        card.get_by_role("button", name="Allow").click()
        assert "got" in first.communicate(timeout=30)[0]
        # The other one is answered on the computer, and leaves the phone.
        self.owner("approve", words=["once"])
        assert "got" in second.communicate(timeout=30)[0]
        self.heading("Nobody is waiting")

    def a_plan(self):
        """Agents ask for one through the gateway."""
        gateway = self.hv("gateway", "--listen", "127.0.0.1:0", "--answer-after", "1")
        address = gateway.stdout.readline().split()[-1]
        wants = {"items": ["GitHub"], "hours": 2, "purpose": "Sort the issues", "request_id": "sort-the-issues"}

        def call(tool, arguments):
            about = {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}
            body = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": arguments, "_meta": about}}
            headers = {"content-type": "application/json", "authorization": f"Bearer {self.late}", "mcp-protocol-version": "2026-07-28", "mcp-method": "tools/call", "mcp-name": tool}
            with urllib.request.urlopen(urllib.request.Request(address, json.dumps(body).encode(), headers)) as answer:
                return json.load(answer)["result"]["structuredContent"]

        try:
            assert call("plan", wants)["status"] == "pending"
            self.heading("An agent is at the door")
            expect(self.page.get_by_label("2 hours, as asked")).to_be_checked()
            self.picture("plan")
            self.press("Allow")
            self.heading("Nobody is waiting")
            end = time.time() + 20
            while (said := call("status", {"request_id": "sort-the-issues"}))["status"] == "pending" and time.time() < end:
                time.sleep(0.5)
            assert said["status"] == "done", said
        finally:
            gateway.terminate()

    def is_woken(self):
        """What the browser's service delivers is empty; the page's worker
        looks for itself what there is to say."""
        self.context.grant_permissions(["notifications"], origin=self.url)
        browser = self.context.new_cdp_session(self.page)
        workers = []
        browser.on("ServiceWorker.workerRegistrationUpdated", lambda told: workers.extend(told["registrations"]))
        browser.send("ServiceWorker.enable")
        self.page.evaluate("navigator.serviceWorker.ready.then(() => 0)")
        asked = self.use(self.early, "Bank")
        self.heading("An agent is at the door")
        shown = "navigator.serviceWorker.ready.then(all => all.getNotifications()).then(all => all.map(one => `${one.title} ${one.body}`))"
        browser.send("ServiceWorker.deliverPushMessage", {"origin": self.url, "registrationId": workers[-1]["registrationId"], "data": ""})
        end = time.time() + 15
        while not (says := self.page.evaluate(shown)) and time.time() < end:
            self.page.wait_for_timeout(200)
        print("  notice:", says)
        assert len(says) == 1 and "Claude Code" in says[0], says
        self.press("Refuse")
        asked.communicate(timeout=30)

    def looks(self):
        asked = self.use(self.early, "Bank")
        self.heading("An agent is at the door")
        self.page.emulate_media(color_scheme="dark")
        self.page.reload()
        self.heading("An agent is at the door")
        self.picture("dark")
        self.page.emulate_media(color_scheme="light")
        wide = self.page.evaluate("document.documentElement.scrollWidth > innerWidth")
        assert not wide, "the page is wider than the phone"
        self.press("Refuse")
        asked.communicate(timeout=30)

    def is_removed(self):
        self.owner("phone", "remove", "pixel")
        self.heading("Answer agents from here")
        # What it allowed ends with it.
        asked = self.use(self.early)
        end = time.time() + 40
        while asked.poll() is None and "GitHub" not in self.owner("approve", words=["no"]) and time.time() < end:
            time.sleep(0.5)
        why = asked.communicate(timeout=30)[1]
        assert "the owner said no" in why, why


def main():
    pictures = sys.argv[1] if len(sys.argv) > 1 else None
    if pictures:
        pathlib.Path(pictures).mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as folder, sync_playwright() as playwright:
        running, url, invite = common.serve_vault(folder, common.serve_mail())
        # The small Chromium shows no notices.
        browser = playwright.chromium.launch(channel="chromium")
        test = Test(folder, browser, url, invite, pictures)
        try:
            for step in (test.same_keys_as_the_server, test.is_paired, test.says_no_and_yes, test.two_at_once, test.a_plan, test.is_woken, test.looks, test.is_removed):
                print(step.__name__)
                step()
            assert not test.wrong, test.wrong
        except Exception:
            print(test.page.locator("body").inner_text(), test.wrong, file=sys.stderr)
            raise
        finally:
            test.hv("broker", "--stop").wait()
            browser.close()
            running.terminate()
    print("ok")


main()
