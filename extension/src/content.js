// Runs next to the page, apart from its scripts. Finds the fields for logging
// in, shows the list of accounts there, and fills in what people choose.
//
// The list is in an open shadow root and says what it did in a status text, so
// that screen readers and agents that work in a browser can use it as well.

(() => {
  const { text, make, icon, logo, ask, trouble } = globalThis.homeVault;
  /** Null until the extension said it. */
  let paired = null;

  // --- passkeys, for page.js --------------------------------------------------

  const answer = (token, result) =>
    window.postMessage({ homeVaultAnswer: { token, result } }, location.origin);
  /** The page wants a passkey if people choose one from the list. */
  let conditional = null;

  window.addEventListener("message", async (event) => {
    const message = event.data?.homeVault;
    if (event.source !== window || !message) return;
    event.stopImmediatePropagation();
    const { type, token, options, kind } = message;
    if (type === "paired") {
      answer(token, await ask({ type }));
    } else if (type === "passkey") {
      const result = await ask({ type, token, options, kind });
      answer(token, result.gone ? { native: true } : result);
    } else if (type === "conditional") {
      conditional = { token, options };
    } else if (type === "abort") {
      if (conditional?.token === token) conditional = null;
      ask({ type, token });
    }
  }, true);

  // --- the fields -------------------------------------------------------------

  const NAME = /user|login|e-?mail|account|identifier|tài.?khoản/i;
  const CODE = /otp|totp|2fa|mfa|two.?factor|one.?time|verif\w*.?code|auth\w*.?code|security.?code|mã.?xác/i;
  const wordsOf = (input) =>
    [input.name, input.id, input.placeholder, input.getAttribute("aria-label")].join(" ");
  const kindsOf = (input) => (input.getAttribute("autocomplete") ?? "").toLowerCase().split(/\s+/);

  function canUse(input) {
    if (input.disabled || input.readOnly) return false;
    const box = input.getBoundingClientRect();
    return box.width > 8 && box.height > 8 && (input.checkVisibility?.({ visibilityProperty: true }) ?? true);
  }

  function* inputsIn(root) {
    for (const element of root.querySelectorAll("*")) {
      if (element instanceof HTMLInputElement) yield element;
      if (element.shadowRoot && element !== host) yield* inputsIn(element.shadowRoot);
    }
  }

  /** What is there to fill in. */
  function look() {
    const inputs = [...inputsIn(document)].filter(canUse);
    const textual = (input) => ["text", "email", "tel", "number", ""].includes(input.type);
    const codes = inputs.filter(
      (input) =>
        kindsOf(input).includes("one-time-code") ||
        ((textual(input) || input.type === "password") && CODE.test(wordsOf(input))),
    );
    const passwords = inputs.filter((input) => input.type === "password" && !codes.includes(input));
    const candidates = inputs.filter((input) => textual(input) && !codes.includes(input));
    let user = candidates.find((input) => kindsOf(input).some((kind) => ["username", "webauthn"].includes(kind)));
    if (!user && passwords.length) {
      // The last one before the password, as long as it is not a search field.
      const before = candidates.filter(
        (input) =>
          input.form === passwords[0].form &&
          input.compareDocumentPosition(passwords[0]) & Node.DOCUMENT_POSITION_FOLLOWING,
      );
      user = before.findLast((input) => input.type === "email" || NAME.test(wordsOf(input))) ?? before.at(-1);
    }
    if (!user && !passwords.length && /log.?in|sign.?in|auth|account|dang.?nhap/i.test(location.pathname + location.hostname)) {
      user = candidates.find(
        (input) => kindsOf(input).includes("email") || input.type === "email" || NAME.test(wordsOf(input)),
      );
    }
    const fresh = passwords.filter((input) => kindsOf(input).includes("new-password"));
    if (!fresh.length && passwords.length > 1) fresh.push(...passwords.slice(-2));
    const current = passwords.find((input) => !fresh.includes(input));
    return { user, current, fresh, codes };
  }

  function put(input, value) {
    input.focus();
    input.value = value;
    for (const type of ["input", "change"]) input.dispatchEvent(new Event(type, { bubbles: true, composed: true }));
  }

  function putCode(codes, value) {
    const one = codes.find((input) => input.maxLength !== 1);
    if (one) return put(one, value);
    codes.slice(0, value.length).forEach((input, at) => put(input, value[at]));
  }

  /** Whether there was a place for any of it. */
  function fill({ username, password, code }) {
    const { user, current, fresh, codes } = look();
    let done = false;
    if (user && username) done = !put(user, username);
    const place = current ?? (fresh.length === 1 ? fresh[0] : null);
    if (place && password) done = !put(place, password);
    if (codes.length && code) done = !putCode(codes, code.value);
    return done;
  }

  // --- the list ---------------------------------------------------------------

  const STYLE = `
    :host { all: initial !important; }
    * { box-sizing: border-box; }
    .all {
      --card: #ffffff; --label: #1b1b1b; --quiet: #5f5f5f; --line: rgb(0 0 0 / .12); --hover: rgb(0 0 0 / .05);
      --fill: #004ed0; --on-fill: #ffffff; --shadow: rgb(0 0 0 / .2); --ring: #000000;
      color-scheme: light; color: var(--label);
      font: 400 14px/1.3 "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif;
    }
    @media (prefers-color-scheme: dark) {
      .all {
        --card: #2b2b2b; --label: #ffffff; --quiet: #c4c4c4; --line: rgb(255 255 255 / .14); --hover: rgb(255 255 255 / .07);
        --fill: #4caeff; --on-fill: #000000; --shadow: rgb(0 0 0 / .5); --ring: #ffffff; color-scheme: dark;
      }
    }
    button { font: inherit; color: inherit; background: none; border: 0; padding: 0; margin: 0; cursor: pointer; }
    button:focus-visible { outline: 2px solid var(--ring); outline-offset: -2px; }
    svg { width: 20px; height: 20px; fill: currentColor; flex: none; display: block; }
    .logo .house { fill: #0a7aff; } .logo .hole { fill: #ffffff; }
    .mark { position: fixed; width: 24px; height: 24px; display: grid; place-items: center; border-radius: 6px; }
    .mark:hover { background: rgb(10 122 255 / .16); }
    .mark svg { width: 16px; height: 16px; }
    .card {
      position: fixed; width: 304px; max-height: 320px; overflow: auto; padding: 4px; border-radius: 12px;
      background: var(--card); border: 1px solid var(--line); box-shadow: 0 8px 24px var(--shadow);
    }
    .row { display: flex; align-items: center; gap: 12px; width: 100%; min-height: 44px; padding: 4px 12px; border-radius: 8px; text-align: start; }
    button.row:hover { background: var(--hover); }
    .row > div { min-width: 0; flex: 1; }
    .row b, .row span { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .row b { font-weight: 500; } .row span { font-size: 12px; color: var(--quiet); }
    .row > svg { color: var(--quiet); }
    .bar { top: 16px; right: 16px; padding: 16px; width: 320px; }
    .bar .head { display: flex; gap: 12px; align-items: center; }
    .bar b { display: block; font-weight: 600; overflow-wrap: anywhere; }
    .bar span { font-size: 12px; color: var(--quiet); overflow-wrap: anywhere; }
    .buttons { display: flex; justify-content: flex-end; gap: 8px; margin-top: 16px; }
    .buttons button { height: 32px; min-width: 80px; padding: 0 16px; border-radius: 8px; border: 1px solid var(--line); font-weight: 500; }
    .buttons button:hover { background: var(--hover); }
    .buttons .main, .buttons .main:hover { background: var(--fill); border-color: transparent; color: var(--on-fill); }
    .status { top: 16px; right: 16px; width: auto; max-width: 320px; padding: 12px 16px; display: flex; gap: 8px; align-items: center; }
  `;

  let host = null;
  let all;
  /** The field that the list is open for. */
  let openFor = null;
  let openSince = 0;
  let card = null;
  let marks = new Map();

  function begin() {
    if (host) return;
    host = document.createElement("home-vault");
    // Above everything else in the page, without taking its room.
    host.popover = "manual";
    const base = "position:fixed;inset:0 auto auto 0;width:0;height:0;margin:0;padding:0;border:0;overflow:visible;background:none;display:block";
    for (const part of base.split(";")) {
      const [name, value] = part.split(":");
      host.style.setProperty(name, value, "important");
    }
    const root = host.attachShadow({ mode: "open" });
    all = make("div", { className: "all" });
    root.append(make("style", { textContent: STYLE }), all);
  }

  function raise() {
    begin();
    if (!host.isConnected) document.documentElement.append(host);
    if (!host.matches(":popover-open")) host.showPopover();
  }

  /** Not when the page made the list hard to see, or moved it under the pointer. */
  function meant(event) {
    if (!event.isTrusted) return false;
    if (card?.contains(event.currentTarget) && performance.now() - openSince < 250) return false;
    for (const element of [host, document.documentElement]) {
      const style = getComputedStyle(element);
      if (Number(style.opacity) < 1 || style.filter !== "none" || style.clipPath !== "none") return false;
    }
    return true;
  }

  const button = (properties, press, ...children) => {
    const made = make("button", { type: "button", ...properties }, ...children);
    // The page should not see it as a click on itself.
    for (const type of ["mousedown", "pointerdown", "mouseup", "pointerup"]) {
      made.addEventListener(type, (event) => event.stopPropagation());
    }
    made.addEventListener("click", (event) => {
      event.stopPropagation();
      if (meant(event)) press();
    });
    return made;
  };

  const row = (glyph, title, more, press) => {
    const words = make("div", {}, make("b", { textContent: title }), more ? make("span", { textContent: more }) : null);
    return press ? button({ className: "row" }, press, icon(glyph), words) : make("div", { className: "row" }, icon(glyph), words);
  };

  function close() {
    card?.remove();
    card = null;
    openFor = null;
  }

  let statusEnds;
  function say(message, glyph = "checkmark") {
    raise();
    all.querySelector(".status")?.remove();
    const status = make("div", { className: "card status", role: "status" });
    all.append(status);
    // Screen readers read what changes, not what was there from the start.
    status.append(icon(glyph), make("div", { textContent: `Home Vault: ${message}` }));
    clearTimeout(statusEnds);
    statusEnds = setTimeout(() => status.remove(), 4000);
  }

  async function choose(item) {
    close();
    const values = await ask({ type: "fill", id: item.id });
    if (values.password === undefined) return say(trouble(values), "dismiss");
    say(fill(values) ? text("filled") : text("notFilled"));
  }

  async function choosePasskey(passkey) {
    const { token, options } = conditional;
    close();
    const result = await ask({ type: "use-passkey", options, id: passkey.id });
    if (!result.done) return say(trouble(result), "dismiss");
    conditional = null;
    answer(token, result);
  }

  async function strongPassword(fresh) {
    close();
    const { password, ...rest } = await ask({ type: "generate" });
    if (!password) return say(trouble(rest), "dismiss");
    for (const input of fresh) put(input, password);
    say(text("generateHint"));
  }

  async function open(input) {
    close();
    raise();
    openFor = input;
    card = make("div", { className: "card", role: "group", ariaLabel: "Home Vault" });
    const mine = card;
    const until = Date.now() + 3 * 60 * 1000;
    let shown = "";
    while (card === mine && Date.now() < until) {
      const now = await ask({ type: "choices", conditional: conditional?.options });
      if (card !== mine) return;
      if (now.state !== shown) {
        shown = now.state;
        mine.replaceChildren(...rowsFor(now, input));
        if (!mine.isConnected) all.append(mine);
        openSince = performance.now();
        place();
      }
      if (now.state !== "locked" && now.state !== "closed") return;
      await new Promise((resolve) => setTimeout(resolve, 1000));
    }
    if (card === mine) close();
  }

  function rowsFor(now, input) {
    const start = () => ask({ type: "show" });
    if (now.state === "locked") return [row("lock", text("unlock"), text("locked"), start)];
    if (now.state === "closed") return [row("open", text("open"), text("closed"), start)];
    if (now.state !== "open") {
      return [row("dismiss", "Home Vault", trouble(now))];
    }
    const { fresh, codes } = look();
    const forCode = codes.includes(input);
    const items = forCode ? now.items.filter((item) => item.totp) : now.items;
    const rows = forCode ? [] : now.passkeys.map((one) => row("key", one.username || one.item, text("passkey"), () => choosePasskey(one)));
    if (fresh.includes(input)) {
      rows.push(row("flash", text("generate"), text("generateHint"), () => strongPassword(fresh)));
    }
    rows.push(...items.map((item) => row(forCode ? "history" : "person", item.username || item.name, item.username ? item.name : text("noUser"), () => choose(item))));
    return rows.length ? rows : [row("person", text("noneHere"), text("noneHint"))];
  }

  function place() {
    for (const [input, mark] of marks) {
      const box = input.getBoundingClientRect();
      const seen = canUse(input) && box.bottom > 0 && box.top < innerHeight;
      mark.style.display = seen ? "" : "none";
      mark.style.left = `${box.right - 32}px`;
      mark.style.top = `${box.top + box.height / 2 - 12}px`;
    }
    if (!card || !openFor) return;
    if (!openFor.isConnected) return close();
    const box = openFor.getBoundingClientRect();
    const height = card.offsetHeight;
    const above = box.bottom + 4 + height > innerHeight && box.top - 4 - height > 0;
    card.style.top = `${above ? box.top - 4 - height : box.bottom + 4}px`;
    card.style.left = `${Math.max(8, Math.min(box.left, innerWidth - 312))}px`;
  }

  function refresh() {
    if (!paired) return;
    const { user, current, fresh, codes } = look();
    const wanted = new Set([user, current, ...fresh, codes[0]].filter(Boolean));
    for (const [input, mark] of marks) {
      if (wanted.has(input)) continue;
      mark.remove();
      marks.delete(input);
    }
    for (const input of wanted) {
      if (marks.has(input)) continue;
      raise();
      const press = () => (openFor === input ? close() : open(input));
      const mark = button({ className: "mark", label: text("show") }, press, logo());
      marks.set(input, mark);
      all.append(mark);
    }
    if (marks.size) raise();
    place();
  }

  // --- saving what people typed -------------------------------------------------

  let told = "";
  function typedNow() {
    if (paired === false) return;
    const { user, current, fresh } = look();
    const password = (fresh.find((input) => input.value) ?? current)?.value ?? "";
    const username = user?.value.trim() ?? "";
    const now = JSON.stringify([username, password]);
    if ((!password && !username) || now === told) return;
    told = now;
    ask({ type: "typed", username, password });
  }

  function offer({ username, name, change }) {
    raise();
    all.querySelector(".bar")?.remove();
    const end = (yes) => async () => {
      bar.remove();
      const result = await ask({ type: "answer-offer", yes });
      if (!yes) return;
      const why = trouble(result);
      if (why) return say(why, "dismiss");
      say(text("saved"));
    };
    const title = text(change ? "changeTitle" : "saveTitle", name);
    const bar = make(
      "div",
      { className: "card bar", role: "dialog", ariaLabel: title },
      make("div", { className: "head" }, logo(), make("div", {}, make("b", { textContent: title }), make("span", { textContent: username }))),
      make(
        "div",
        { className: "buttons" },
        button({ textContent: text("notNow") }, end(false)),
        button({ className: "main", textContent: text(change ? "change" : "save") }, end(true)),
      ),
    );
    all.append(bar);
  }

  chrome.runtime.onMessage.addListener((message, sender, reply) => {
    if (sender.id !== chrome.runtime.id) return;
    if (message.type === "offer") offer(message.offer);
    if (message.type === "fill") {
      // The tab may show another page by now.
      const same = new URL(message.url).origin === location.origin;
      const filled = same && fill(message.values);
      if (filled) say(text("filled"));
      reply({ filled });
    }
  });

  // --- start --------------------------------------------------------------------

  async function start() {
    paired = !!(await ask({ type: "paired" })).paired;
    if (!paired) {
      // People may pair it while the page is open.
      document.addEventListener("visibilitychange", start, { once: true });
      return;
    }
    if (window === window.top) {
      const { offer: found } = await ask({ type: "any-offer" });
      if (found) offer(found);
    }
    let soon = null;
    const later = () => {
      soon ??= setTimeout(() => {
        soon = null;
        refresh();
      }, 200);
    };
    let frame = 0;
    const follow = () => {
      if (!marks.size || frame) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        place();
      });
    };
    refresh();
    const watched = ["class", "style", "hidden", "type", "disabled", "readonly"];
    new MutationObserver((changes) => {
      if (changes.every((change) => change.target === host)) return;
      later();
    }).observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: watched });
    addEventListener("scroll", follow, { capture: true, passive: true });
    addEventListener("resize", follow, { passive: true });
    addEventListener("focusin", later, true);
    addEventListener("pointerdown", (event) => {
      if (card && !event.composedPath().includes(host)) close();
    }, true);
    addEventListener("keydown", (event) => {
      if (event.key === "Escape" && card) close();
    }, true);
  }
  // Not in start(), because people can be faster than the first answer.
  addEventListener("submit", typedNow, true);
  addEventListener("keydown", (event) => {
    if (event.isTrusted && event.key === "Enter" && event.target instanceof HTMLInputElement) typedNow();
  }, true);
  addEventListener("click", (event) => {
    if (event.isTrusted && event.target.closest?.("button, input[type=submit], [role=button]")) typedNow();
  }, true);
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start, { once: true });
  else start();
})();
