// The window under the button in the toolbar.

(() => {
  const { text, make, icon, logo, ask, trouble, materials } = globalThis.homeVault;
  const view = document.getElementById("window");
  const status = make("div", { role: "status" });
  document.documentElement.lang = chrome.i18n.getUILanguage();
  let tab;

  const say = (message) => (status.textContent = message);
  const button = (className, words, press) =>
    make("button", { type: "button", className, textContent: words, onclick: press });

  let picking = false;
  const header = () => {
    const panel = make("div", { className: "group", hidden: !picking }, materials());
    const more = make("button", { type: "button", className: "icon", label: text("more") }, icon("look"));
    more.setAttribute("aria-expanded", `${picking}`);
    more.addEventListener("click", () => {
      picking = !picking;
      panel.hidden = !picking;
      more.setAttribute("aria-expanded", `${picking}`);
    });
    return make("div", { className: "head" }, make("header", {}, logo(), make("h1", { textContent: "Home Vault" }), more), panel);
  };

  const empty = (glyph, title, hint, action) =>
    make("div", { className: "empty" }, icon(glyph), make("h2", { textContent: title }), make("p", { textContent: hint }), action);

  /** Leaving is not a thing to do by accident. */
  function leave(words) {
    let sure = false;
    const link = button("link", words, async () => {
      if (!sure) {
        sure = true;
        link.textContent = text("sure");
        return;
      }
      await ask({ type: "forget" });
      refresh();
    });
    return link;
  }

  function footer(by) {
    if (by === "server") {
      const lock = button("link", text("lockNow"), async () => {
        await ask({ type: "lock" });
        refresh();
      });
      const all = button("link", text("openVault"), () => {
        chrome.tabs.create({ url: "vault.html" });
        window.close();
      });
      return make("footer", {}, all, lock, leave(text("logout")));
    }
    const open = button("link", text("open"), async () => {
      await ask({ type: "show" });
      window.close();
    });
    return make("footer", {}, open, leave(text("unpair")));
  }

  async function staying() {
    const { stay } = await ask({ type: "settings" });
    const box = make("input", { type: "checkbox", checked: stay });
    box.addEventListener("change", () => ask({ type: "change", wanted: { stay: box.checked } }));
    const words = make("div", {}, make("b", { textContent: text("stay") }), make("span", { textContent: text("stayHint") }));
    return make("div", { className: "group" }, make("label", { className: "pick wraps" }, words, box));
  }

  function setUp(why = "") {
    const go = button("wide main", text("setUp"), () => {
      chrome.tabs.create({ url: "setup.html" });
      window.close();
    });
    view.replaceChildren(header(), empty("lock", text("unpaired"), why, go));
  }

  const isPage = () => /^https?:/.test(tab?.url ?? "");

  function rowOf(item) {
    const name = item.username || item.name;
    const copy = (field) => async () => {
      const result = await ask({ type: "copy", url: tab.url, id: item.id, field });
      const why = trouble(result);
      if (why) return say(why);
      // The app copies by itself, and clears it again.
      if (result.copy === undefined) return done(text("copied"));
      await navigator.clipboard.writeText(result.copy);
      done(text("copiedShort"));
    };
    const done = (words) => {
      say(words);
      pick.classList.add("done");
      setTimeout(() => pick.classList.remove("done"), 1100);
    };
    const pick = make(
      "button",
      {
        type: "button",
        className: "pick",
        label: `${text("fill")}: ${name}`,
        onclick: async () => {
          const result = await ask({ type: "fill-page", url: tab.url, id: item.id, tab: tab.id });
          if (result.filled) return window.close();
          say(result.filled === false ? text("notFilled") : trouble(result));
        },
      },
      icon("user"),
      make("div", {}, make("b", { textContent: name }), make("span", { textContent: item.username ? item.name : text("noUser") })),
    );
    const small = (glyph, key, field) =>
      make("button", { type: "button", className: "icon", label: text(key, name), onclick: copy(field) }, icon(glyph));
    return make(
      "div",
      { className: "row" },
      pick,
      item.totp ? small("clock", "copyCode", "code") : null,
      item.password ? small("copy", "copyPassword", "password") : null,
    );
  }

  /** The setup of one-time codes that the page shows as a QR code. */
  async function scan() {
    const picture = new Image();
    picture.src = await chrome.tabs.captureVisibleTab({ format: "png" });
    await picture.decode();
    const { naturalWidth: width, naturalHeight: height } = picture;
    const canvas = new OffscreenCanvas(width, height);
    const context = canvas.getContext("2d", { willReadFrequently: true });
    context.drawImage(picture, 0, 0);
    const { data } = context.getImageData(0, 0, width, height);
    const points = new Uint8Array(width * height);
    for (let at = 0; at < points.length; at++) {
      points[at] = (data[at * 4] * 3 + data[at * 4 + 1] * 6 + data[at * 4 + 2]) / 10;
    }
    const vault = await import("./wasm/vault.js");
    await vault.default();
    return vault.read_qr(points, width).find((one) => /^otpauth:\/\/totp\//i.test(one));
  }

  async function chooseForCode(items) {
    say(text("scanning"));
    const totp = await scan().catch(() => null);
    if (!totp) return say(text("noQr"));
    const name = decodeURIComponent(new URL(totp).pathname.split("/").pop());
    const username = name.split(":").pop().trim();
    const save = async (id) => {
      const why = trouble(await ask({ type: "save-code", url: tab.url, id, username, totp }));
      if (why) return say(why);
      await refresh();
      say(text("saved"));
    };
    const row = (glyph, title, hint, id) =>
      make(
        "button",
        { type: "button", className: "pick", onclick: () => save(id) },
        icon(glyph),
        make("div", {}, make("b", { textContent: title }), make("span", { textContent: hint })),
      );
    const rows = items.map((item) => row("user", item.username || item.name, text(item.totp ? "replacesCode" : "addsCode"), item.id));
    say("");
    view.replaceChildren(
      header(),
      make("h2", { textContent: text("codeFound") }),
      make("p", { textContent: name }),
      make("div", { className: "group scrolls" }, make("div", {}, ...rows, row("add", text("newItem"), username, null))),
      status,
      make("footer", {}, button("link", text("cancel"), refresh)),
    );
  }

  let shown = 0;
  async function refresh() {
    const mine = ++shown;
    const { state, by, ...rest } = await ask({ type: "status" });
    if (mine !== shown) return;
    if (state === "unpaired") return setUp();
    if (state === "locked" && by === "server") {
      const form = globalThis.homeVaultUnlock(refresh);
      view.replaceChildren(header(), form, make("footer", {}, make("span"), leave(text("logout"))));
      form.querySelector("input").focus();
      return;
    }
    if (state === "locked" || state === "closed") {
      const act = button("wide main", text(state === "locked" ? "unlock" : "open"), () => ask({ type: "show" }));
      view.replaceChildren(header(), empty(state === "locked" ? "lock" : "house", text(state), text("lockedHint"), act), footer());
      // It opens by itself once people unlocked it.
      const again = async () => {
        if (mine !== shown) return;
        const now = await ask({ type: "status" });
        if (now.state !== state) return refresh();
        setTimeout(again, 1000);
      };
      setTimeout(again, 1000);
      return;
    }
    if (state !== "open") {
      view.replaceChildren(header(), empty("browser", "Home Vault", trouble({ state, ...rest })), footer(by));
      return;
    }
    // This was only opened for unlocking.
    if (location.hash === "#window") return window.close();
    const result = isPage() ? await ask({ type: "logins", url: tab.url }) : { items: [] };
    if (result.state === "unknown") return setUp(text("unknown"));
    if (!result.items) {
      view.replaceChildren(header(), empty("close", "Home Vault", trouble(result)), footer(by));
      return;
    }
    const list = result.items.length
      ? make("div", { className: "group scrolls" }, make("div", {}, ...result.items.map(rowOf)))
      : empty("key", text("noneHere"), text("noneHint"));
    const more = by === "server" ? [await staying()] : [];
    if (isPage()) more.unshift(button("wide", text("scan"), () => chooseForCode(result.items)));
    say("");
    view.replaceChildren(header(), list, ...more, status, footer(by));
  }

  chrome.tabs.query({ active: true, currentWindow: true }).then(([found]) => {
    tab = found;
    refresh();
  });
})();
