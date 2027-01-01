// Runs next to the page, apart from its scripts. Finds the fields for logging
// in, shows the list of accounts there, and fills in what people choose.
//
// The list is in an open shadow root and says what it did in a status text, so
// that screen readers and agents that work in a browser can use it as well.

(() => {
  const { text, make, icon, logo, wear, ask, trouble } = globalThis.homeVault;
  /** Null until the extension said it. */
  let paired = null;
  /** This is a part from another site, as many shops have for bank cards. */
  let onlyCards = false;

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

  // Pages say best what a field of a bank card is for in `autocomplete`. Where
  // they do not, only a number of a card makes the fields around it part of one.
  const CARD = [
    ["number", "cc-number", /card.?(number|num|no\b)|cc.?num|số.?thẻ/i],
    ["code", "cc-csc", /\b(cvv|cvc|csc|cvn)|(security|verification|card).?code/i],
    ["month", "cc-exp-month", /exp\w*.{0,8}month|month.{0,8}exp/i],
    ["year", "cc-exp-year", /exp\w*.{0,8}year|year.{0,8}exp/i],
    ["until", "cc-exp", /expir|exp.?date|valid.?(until|thru)|hết.?hạn/i],
    ["holder", "cc-name", /card.?holder|name.?on.?card|chủ.?thẻ/i],
  ];

  /** The fields of a bank card, by what goes into them. */
  function cardIn(inputs) {
    const found = {};
    const usable = inputs.filter((input) => !["hidden", "checkbox", "radio", "submit", "button", "search"].includes(input.type));
    const take = (test) => {
      for (const input of usable) {
        if (Object.values(found).includes(input)) continue;
        const kind = CARD.find((one) => !found[one[0]] && test(input, one));
        if (kind) found[kind[0]] = input;
      }
    };
    take((input, [, kind]) => kindsOf(input).includes(kind));
    if (found.number || usable.some((input) => CARD[0][2].test(wordsOf(input)))) {
      take((input, [, , words]) => words.test(wordsOf(input)));
    }
    return found;
  }

  function canUse(input) {
    if (input.disabled || input.readOnly) return false;
    const box = input.getBoundingClientRect();
    return box.width > 8 && box.height > 8 && (input.checkVisibility?.({ visibilityProperty: true }) ?? true);
  }

  function* inputsIn(root) {
    for (const element of root.querySelectorAll("*")) {
      if (element instanceof HTMLInputElement || element instanceof HTMLSelectElement) yield element;
      if (element.shadowRoot && element !== host) yield* inputsIn(element.shadowRoot);
    }
  }

  /** What is there to fill in. */
  function look() {
    const all = [...inputsIn(document)].filter(canUse);
    const card = cardIn(all);
    if (onlyCards) return { fresh: [], codes: [], card };
    const inputs = all.filter((input) => input instanceof HTMLInputElement && !Object.values(card).includes(input));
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
    return { user, current, fresh, codes, card };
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

  /** Pages want "7", "07" or "July", and "2030" or "30". */
  function pick(select, values) {
    const said = [...select.options].map((option) => [option, option.value.trim(), option.text.trim()]);
    const found = said.find(([, ...words]) => words.some((word) => values.includes(word)));
    if (found) put(select, found[0].value);
    return !!found;
  }

  function fillCard({ number, holder, month, year, code }) {
    const { card } = look();
    const mm = month && month.padStart(2, "0");
    const yy = year.slice(-2);
    const yyyy = yy && `20${yy}`;
    const long = (input) => input.maxLength === 7 || /y{4}|a{4}|n{4}/i.test(input.placeholder);
    const values = {
      number,
      holder,
      code,
      month: mm,
      year: card.year && (card.year.maxLength === 2 || /^yy$/i.test(card.year.placeholder) ? yy : yyyy),
      until: card.until && mm && yy && (card.until.type === "month" ? `${yyyy}-${mm}` : `${mm}/${long(card.until) ? yyyy : yy}`),
    };
    let done = false;
    for (const [what, input] of Object.entries(card)) {
      if (!values[what]) continue;
      if (input instanceof HTMLSelectElement) {
        const ways = { month: [mm, `${Number(mm)}`], year: [yyyy, yy] }[what] ?? [values[what]];
        done = pick(input, ways) || done;
      } else {
        put(input, values[what]);
        done = true;
      }
    }
    return done;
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

  // The colours of the materials, without their pictures: a page could tell
  // from those that Home Vault is here.
  const STYLE = `
    :host { all: initial !important; }
    * { box-sizing: border-box; }
    .all {
      --card: linear-gradient(#ffffff, #f6f9fe); --ink: #101a2b; --ink2: #4c5a70; --words: #1650b8; --line: rgb(22 80 184 / .16);
      --fill: #1650b8; --on-fill: #ffffff; --shadow: rgb(30 60 120 / .22); --edge: inset 0 1px 0 #fff, inset 0 -2px 3px rgb(90 130 200 / .22);
      --r: 16px; --r2: 10px; --time: .19s; --run: ease-out;
      color-scheme: light; color: var(--ink); font: 400 14px/1.3 "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif;
    }
    .glass { --card: linear-gradient(160deg, #ffffff, #f1f1fd); --ink: #0e1626; --ink2: #2b3547; --words: #0a50c4; --line: rgb(20 40 90 / .14);
      --fill: linear-gradient(#1f63cb, #3f7fe2); --edge: inset 0 1px 0 #fff, inset 1px 0 0 #fff, inset -1px -1px 0 rgb(120 150 220 / .3); --time: .3s; }
    .paper { --card: #fcf6ea; --ink: #2a1c10; --ink2: #665039; --words: #a5341d; --line: rgb(90 50 16 / .2);
      --fill: #b23a22; --on-fill: #fffaf0; --shadow: rgb(90 50 16 / .35); --edge: inset 0 1px 0 #fffdf6; --r: 5px; --r2: 4px; --time: .01s; }
    .ink { --card: #f8f8f6; --ink: #121317; --ink2: #53545a; --words: #121317; --line: rgb(18 19 23 / .3);
      --fill: #15161a; --shadow: rgb(0 0 0 / .2); --edge: inset 0 0 0 1px rgb(18 19 23 / .55); --r: 13px 11px 14px 10px; --r2: 9px 7px 10px 8px; --time: .9s; --run: cubic-bezier(.1, .7, .2, 1); }
    .wool { --card: #fbfaf4; --ink: #14302a; --ink2: #45605a; --words: #a3201a; --line: rgb(20 48 42 / .2);
      --fill: #b3221a; --shadow: rgb(20 48 42 / .3); --edge: inset 0 1px 0 #fff; --r: 14px; --r2: 9px; --time: .28s; }
    .lacquer { --card: #fdf8ec; --ink: #2b0f08; --ink2: #6a4130; --words: #9a1a0e; --line: rgb(106 40 20 / .2);
      --fill: #a5190f; --on-fill: #fff1d8; --shadow: rgb(59 26 13 / .3); --edge: inset 0 0 0 1px #b0522c, inset 0 0 0 2px #e6ad4f; --r: 8px; --r2: 6px; --time: .42s; }
    .classic { --card: #ffffff; --ink: #1d1d20; --ink2: #5d5d66; --words: #015c5f; --line: rgb(0 0 0 / .05);
      --fill: linear-gradient(#90d9dc, #85ced1); --on-fill: #002a2c; --shadow: rgb(0 0 0 / .18); --edge: 0 0 0 .75px rgb(0 0 0 / .22); --r: 10px; --r2: 7px; --time: .01s; }
    @media (prefers-color-scheme: dark) {
      .all { --card: linear-gradient(#1d2540, #1a213a); --ink: #eff3fa; --ink2: #a9b4c6; --words: #86b2ff; --line: rgb(134 178 255 / .2);
        --fill: #2f62c4; --shadow: rgb(0 0 0 / .55); --edge: inset 0 1px 0 rgb(150 180 240 / .3); color-scheme: dark; }
      .glass { --card: linear-gradient(160deg, #1b2342, #241d3c); --ink: #f4f7fd; --ink2: #dbe2ee; --words: #9fd0ff; --line: rgb(255 255 255 / .16);
        --fill: #55adff; --on-fill: #04101f; --edge: inset 0 0 0 1px rgb(255 255 255 / .22); }
      .paper { --card: #371b10; --ink: #f6ead6; --ink2: #c4b097; --words: #ffb878; --line: rgb(255 184 120 / .22); --fill: #f09a55; --on-fill: #2a1003; --edge: inset 0 1px 0 rgb(255 190 130 / .18); }
      .ink { --card: #17181c; --ink: #f0f0f2; --ink2: #a9a9b0; --words: #f0f0f2; --line: rgb(240 240 242 / .3); --fill: #eeeff2; --on-fill: #0c0d10; --edge: inset 0 0 0 1px rgb(240 240 242 / .5); }
      .wool { --card: #1b352d; --ink: #f6f3ea; --ink2: #b7ccc3; --words: #ffa294; --line: rgb(246 243 234 / .2); --fill: #b8281f; --edge: inset 0 1px 0 rgb(255 255 255 / .12); }
      .classic { --card: #303034; --ink: #f0f0f2; --ink2: #b9b9c1; --words: #84cccf; --line: rgb(255 255 255 / .08); --fill: linear-gradient(#90d9dc, #85ced1); --on-fill: #002a2c; --edge: 0 0 0 .75px #000, inset 0 0 0 1px rgb(255 255 255 / .1); }
      .lacquer { --card: #1c0e0a; --ink: #ffeccb; --ink2: #d9b78d; --words: #f2bd62; --line: rgb(242 189 98 / .2); --fill: #e2a745; --on-fill: #2c0d04; --edge: inset 0 0 0 1px #8a2412, inset 0 0 0 2px rgb(230 173 79 / .5); }
    }
    button { font: inherit; color: inherit; background: none; border: 0; padding: 0; margin: 0; cursor: pointer; }
    button:focus-visible { outline: 2px solid var(--words); outline-offset: -2px; }
    svg { width: 20px; height: 20px; fill: currentColor; fill-rule: evenodd; flex: none; display: block; }
    .body { opacity: .24; } .pane { opacity: .26; } .paper .body, .wool .body, .lacquer .body { opacity: .38; }
    .logo { display: grid; place-items: center; width: 20px; height: 20px; border-radius: var(--r2); background: var(--fill); color: var(--on-fill); flex: none; }
    .logo svg { width: 15px; height: 15px; }
    .bar .logo { width: 36px; height: 36px; } .bar .logo svg { width: 24px; height: 24px; }
    .mark { position: fixed; width: 24px; height: 24px; display: grid; place-items: center; transition: scale .12s; }
    .mark:hover { scale: 1.12; } .mark:active { scale: .94; }
    .card {
      position: fixed; width: 304px; max-height: 320px; overflow: auto; padding: 6px; border-radius: var(--r);
      background: var(--card); box-shadow: var(--edge), 0 1px 2px var(--shadow), 0 10px 28px var(--shadow);
    }
    .row { position: relative; isolation: isolate; overflow: hidden; display: flex; align-items: center; gap: 12px; width: 100%; min-height: 46px; padding: 4px 12px; border-radius: var(--r2); text-align: start; transition: color .1s; }
    button.row::before { content: ""; position: absolute; inset: 0; z-index: -1; background: var(--fill); clip-path: circle(0 at var(--x, 50%) var(--y, 50%)); }
    button.row:hover { background: var(--line); }
    button.row:active, .buttons button:active { color: var(--on-fill); }
    button.row:active::before { clip-path: circle(150% at var(--x, 50%) var(--y, 50%)); transition: clip-path var(--time) var(--run); }
    button.row:active span, button.row:active > svg { color: inherit; }
    .row > div { min-width: 0; flex: 1; }
    .row b, .row div span { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .row div span { white-space: normal; }
    .row b { font-weight: 500; } .row div span { font-size: 12px; color: var(--ink2); }
    .row > svg { color: var(--words); }
    .bar { top: 16px; right: 16px; padding: 16px; width: 320px; }
    .bar .head { display: flex; gap: 12px; align-items: center; }
    .bar b { display: block; font-weight: 600; overflow-wrap: anywhere; }
    .bar .head div span { font-size: 12px; color: var(--ink2); overflow-wrap: anywhere; }
    .buttons { display: flex; justify-content: flex-end; gap: 8px; margin-top: 16px; }
    .buttons button { height: 32px; min-width: 80px; padding: 0 16px; border-radius: var(--r2); box-shadow: var(--edge), 0 1px 3px var(--shadow); font-weight: 500; }
    .buttons button:hover { background: var(--line); }
    .buttons .never { min-width: 0; padding: 0 8px; margin-inline: -8px auto; box-shadow: none; font-weight: 400; color: var(--ink2); }
    .buttons button:active { background: var(--fill); }
    .buttons .main, .buttons .main:hover { background: var(--fill); color: var(--on-fill); box-shadow: 0 1px 3px var(--shadow); }
    .status { top: 16px; right: 16px; width: auto; max-width: 320px; padding: 12px 16px; display: flex; gap: 8px; align-items: center; }
    .status > svg { color: var(--words); }
    @media (prefers-reduced-motion: reduce) { .all { --time: 0s; } .mark { transition: none; } }
  `;

  let host = null;
  let material = "";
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
    all = make("div", { className: `all ${material}` });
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
    made.addEventListener("pointerdown", ({ offsetX, offsetY }) => {
      made.style.setProperty("--x", `${offsetX}px`);
      made.style.setProperty("--y", `${offsetY}px`);
    });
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
  function say(message, glyph = "check") {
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
    if (values.password === undefined) return say(trouble(values), "close");
    say(fill(values) ? text("filled") : text("notFilled"));
  }

  async function chooseCard(item) {
    close();
    const values = await ask({ type: "fill-card", id: item.id });
    if (values.number === undefined) return say(trouble(values), "close");
    say(fillCard(values) ? text("filled") : text("notFilled"));
  }

  async function choosePasskey(passkey) {
    const { token, options } = conditional;
    close();
    const result = await ask({ type: "use-passkey", options, id: passkey.id });
    if (!result.done) return say(trouble(result), "close");
    conditional = null;
    answer(token, result);
  }

  async function strongPassword(fresh) {
    close();
    const { password, ...rest } = await ask({ type: "generate" });
    if (!password) return say(trouble(rest), "close");
    for (const input of fresh) put(input, password);
    say(text("generateHint"));
  }

  async function open(input, byKey = false) {
    close();
    raise();
    openFor = input;
    card = make("div", { className: "card", role: "group", ariaLabel: "Home Vault" });
    const mine = card;
    const until = Date.now() + 3 * 60 * 1000;
    const forCard = Object.values(look().card).includes(input);
    let shown = "";
    while (card === mine && Date.now() < until) {
      const now = await ask(forCard ? { type: "cards" } : { type: "choices", conditional: conditional?.options });
      if (card !== mine) return;
      if (now.state !== shown) {
        shown = now.state;
        mine.replaceChildren(...rowsFor(now, input));
        if (!mine.isConnected) all.append(mine);
        openSince = performance.now();
        place();
        if (byKey) mine.querySelector("button")?.focus();
      }
      if (now.state !== "locked" && now.state !== "closed") return;
      await new Promise((resolve) => setTimeout(resolve, 1000));
    }
    if (card === mine) close();
  }

  function rowsFor(now, input) {
    const start = () => ask({ type: "show" });
    if (now.state === "locked") return [row("lock", text("unlock"), text("locked"), start)];
    if (now.state === "closed") return [row("house", text("open"), text("closed"), start)];
    if (now.state !== "open") {
      return [row("close", "Home Vault", trouble(now))];
    }
    if (now.cards) {
      if (!now.cards.length) return [row("card", text("noCards"), text("noCardsHint"))];
      return now.cards.map((one) => row("card", one.name, text("cardHint", one.last, now.site), () => chooseCard(one)));
    }
    const { fresh, codes } = look();
    const forCode = codes.includes(input);
    const items = forCode ? now.items.filter((item) => item.totp) : now.items;
    const rows = forCode ? [] : now.passkeys.map((one) => row("key", one.username || one.item, text("passkey"), () => choosePasskey(one)));
    if (fresh.includes(input)) {
      rows.push(row("generate", text("generate"), text("generateHint"), () => strongPassword(fresh)));
    }
    rows.push(...items.map((item) => row(forCode ? "clock" : "user", item.username || item.name, item.username ? item.name : text("noUser"), () => choose(item))));
    return rows.length ? rows : [row("user", text("noneHere"), text("noneHint"))];
  }

  /** For the keys that people set in the browser. */
  async function quick() {
    if (!paired) return;
    const { user, current, fresh, codes, card: bank } = look();
    const input = codes[0] ?? current ?? user ?? fresh[0] ?? bank.number;
    if (!input) {
      // A part of the page may have what the page itself has not.
      if (window === window.top && !document.querySelector("iframe")) say(text("nothingToFill"), "close");
      return;
    }
    if (input !== bank.number && !(fresh.length && !current)) {
      const now = await ask({ type: "choices", conditional: conditional?.options });
      const items = (now.items ?? []).filter((item) => input !== codes[0] || item.totp);
      if (items.length === 1 && !now.passkeys.length) return choose(items[0]);
    }
    open(input, true);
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
    const { user, current, fresh, codes, card: bank } = look();
    const ofCard = Object.values(bank).filter((input) => input instanceof HTMLInputElement);
    const wanted = new Set([user, current, ...fresh, codes[0], bank.number ?? ofCard[0]].filter(Boolean));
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
    if (paired === false || onlyCards) return;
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
    const end = (yes, never = false) => async () => {
      bar.remove();
      const result = await ask({ type: "answer-offer", yes, never });
      if (never && !trouble(result)) say(text("neverHint"));
      if (!yes) return;
      const why = trouble(result);
      if (why) return say(why, "close");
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
        // What is in the vault already is worth asking about everywhere.
        change ? null : button({ className: "never", textContent: text("never") }, end(false, true)),
        button({ textContent: text("notNow") }, end(false)),
        button({ className: "main", textContent: text(change ? "change" : "save") }, end(true)),
      ),
    );
    all.append(bar);
  }

  chrome.runtime.onMessage.addListener((message, sender, reply) => {
    if (sender.id !== chrome.runtime.id) return;
    if (message.type === "offer") offer(message.offer);
    if (message.type === "quick") quick();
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
    const known = await ask({ type: "paired" });
    paired = !!(known.paired || known.cards);
    onlyCards = !known.paired && paired;
    if (!paired) {
      // People may pair it while the page is open.
      document.addEventListener("visibilitychange", start, { once: true });
      return;
    }
    const look = await ask({ type: "look" });
    if (look.drawings) {
      wear(look.drawings);
      material = look.material;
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
      if (!card) return;
      if (event.key === "Escape") return close();
      const rows = [...card.querySelectorAll("button")];
      const at = rows.indexOf(host.shadowRoot.activeElement);
      const by = { ArrowDown: 1, ArrowUp: -1 }[event.key];
      if (at < 0 || !by) return;
      event.preventDefault();
      event.stopPropagation();
      rows[(at + by + rows.length) % rows.length].focus();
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
