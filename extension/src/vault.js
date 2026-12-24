// The page for the whole vault, for people who do not use the desktop app.

(() => {
  const { text, make, icon, logo, ask, trouble, passkeys } = globalThis.homeVault;
  const view = document.getElementById("window");
  document.documentElement.lang = chrome.i18n.getUILanguage();

  /** What is on the page now. */
  const now = { page: "items", items: [], agents: [], chosen: null, query: "", account: null };

  const manage = (call) => tell({ type: "manage", ask: call });

  /** Gives null when it did not work, and says why. */
  async function tell(message) {
    const result = await ask(message);
    const why = trouble(result);
    if (!why) return result;
    if (result.state) start();
    else say(why, true);
    return null;
  }

  const status = make("div", { role: "status" });
  let statusEnds;
  function say(message, bad = false) {
    status.textContent = message;
    status.classList.toggle("trouble", bad);
    clearTimeout(statusEnds);
    statusEnds = setTimeout(() => (status.textContent = ""), 5000);
  }

  const button = (className, words, press) =>
    make("button", { type: "button", className, textContent: words, onclick: press });
  const small = (glyph, label, press) => make("button", { type: "button", className: "icon", label, onclick: press }, icon(glyph));

  /** Asks once more, right where it was pressed. */
  function sure(className, words, press) {
    let once = false;
    const made = button(className, words, () => {
      if (once) return press();
      once = true;
      made.textContent = text("sure");
      setTimeout(() => {
        once = false;
        made.textContent = words;
      }, 4000);
    });
    return made;
  }

  const empty = (glyph, title, hint, action) =>
    make("div", { className: "empty" }, icon(glyph), make("h2", { textContent: title }), make("p", { textContent: hint ?? "" }), action);

  async function copy(value) {
    await navigator.clipboard.writeText(value);
    say(text("copiedShort"));
  }

  // --- the frame ----------------------------------------------------------------

  const nav = make("nav");
  const main = make("main");

  function frame() {
    const tab = (page, glyph, words) => {
      const made = make("button", { type: "button", className: "tab", onclick: () => go(page) }, icon(glyph), words);
      if (now.page === page) made.setAttribute("aria-current", "page");
      return made;
    };
    const lock = button("link", text("lockNow"), async () => {
      await ask({ type: "lock" });
      start();
    });
    nav.replaceChildren(
      make("header", {}, logo(), make("h1", { textContent: "Home Vault" })),
      tab("items", "key", text("passwords")),
      tab("agents", "person", text("agents")),
      tab("account", "lock", text("accountPage")),
      make("div", { className: "who" }, make("b", { textContent: now.account.name }), make("span", { textContent: now.account.server }), lock),
    );
  }

  function go(page) {
    now.page = page;
    now.chosen = null;
    frame();
    return { items, agents, account }[page]();
  }

  // --- items ----------------------------------------------------------------------

  const list = make("div", { className: "list" });
  const detail = make("section", { className: "detail" });

  async function items() {
    const found = await manage({ call: "items" });
    if (!found || now.page !== "items") return;
    now.items = found.items;
    const search = make("input", { type: "search", placeholder: text("search"), ariaLabel: text("search"), value: now.query });
    search.addEventListener("input", () => {
      now.query = search.value;
      rows();
    });
    const top = make("div", { className: "top" }, search, small("add", text("addItem"), () => edit(null)));
    main.className = "split";
    main.replaceChildren(make("section", { className: "side" }, top, list), detail);
    rows();
    await show(now.chosen);
  }

  function rows() {
    const words = now.query.toLowerCase().split(/\s+/).filter(Boolean);
    const fits = (item) => {
      const all = [item.name, item.about, ...item.urls].join("\n").toLowerCase();
      return words.every((word) => all.includes(word));
    };
    const found = now.items.filter(fits);
    const made = found.map((item) => {
      const words = make("div", {}, make("b", { textContent: item.name }), make("span", { textContent: item.about }));
      const row = make("button", { type: "button", className: "pick", onclick: () => show(item.id) }, words);
      if (item.id === now.chosen) row.setAttribute("aria-current", "true");
      return row;
    });
    const nothing = now.items.length
      ? empty("dismiss", text("noMatch"))
      : empty("key", text("noItems"), text("noItemsHint"), button("wide main", text("addItem"), () => edit(null)));
    list.replaceChildren(...(made.length ? made : [nothing]));
  }

  const LABELS = { code: "security" };
  const labelOf = (key) => text(LABELS[key] ?? key);

  async function show(id) {
    now.chosen = id;
    rows();
    const known = now.items.some((item) => item.id === id);
    main.classList.toggle("chosen", known);
    if (!known) return detail.replaceChildren(now.items.length ? empty("key", text("chooseItem")) : "");
    const item = await manage({ call: "item", id });
    if (!item || now.chosen !== id) return;
    const value = async (field) => (await manage({ call: "value", id, field }))?.value;

    const fields = item.fields.map(({ key, secret, value: shown }) => {
      const words = make("span", { className: "value", textContent: secret ? "••••••••••" : shown });
      let open = false;
      const eye = secret
        ? button("link", text("reveal"), async () => {
            const real = open ? "••••••••••" : await value(key);
            if (real === undefined) return;
            open = !open;
            words.textContent = real;
            eye.textContent = text(open ? "hide" : "reveal");
          })
        : null;
      const take = small("copy", `${text("copy")} ${labelOf(key)}`, async () => {
        const real = await value(key);
        if (real !== undefined) await copy(real);
      });
      return make("div", { className: "field" }, make("div", {}, make("span", { textContent: labelOf(key) }), words), eye, take);
    });
    const before = item.fields.filter(({ key }) => key === "username" || key === "password").length;
    if (item.code) fields.splice(before, 0, codeOf(item));
    for (const { url, rule } of item.addresses) {
      const words = make("div", {}, make("span", { textContent: `${text("url")} · ${text(`rule_${rule}`)}` }), make("span", { className: "value", textContent: url }));
      fields.push(make("div", { className: "field" }, words, small("copy", `${text("copy")} ${text("url")}`, () => copy(url))));
    }
    for (const site of item.passkeys) {
      fields.push(make("div", { className: "field" }, make("div", {}, make("span", { textContent: text("passkey") }), make("span", { className: "value", textContent: site }))));
    }

    const sharing = make("div");
    detail.replaceChildren(
      make(
        "div",
        { className: "top" },
        small("dismiss", text("back"), () => show(null)),
        make("h1", { textContent: item.name }),
        button("wide", text("edit"), () => edit(id)),
        sure("wide danger", text("delete"), async () => {
          if (!(await manage({ call: "delete", id }))) return;
          now.chosen = null;
          await items();
        }),
      ),
      make("div", { className: "group" }, ...fields),
      sharing,
    );
    const found = await manage({ call: "agents" });
    if (!found || now.chosen !== id) return;
    now.agents = found.agents;
    if (now.agents.length) sharing.replaceChildren(make("h2", { textContent: text("canUse") }), sharesOf(id));
  }

  function codeOf(item) {
    const words = make("span", { className: "value code-now" });
    const left = make("span");
    const tell = ({ value, seconds }) => {
      words.textContent = value.replace(/^(\d{3})(\d+)$/, "$1 $2");
      left.textContent = `${seconds} s`;
    };
    let { code } = item;
    tell(code);
    const timer = setInterval(async () => {
      if (!words.isConnected) return clearInterval(timer);
      code = { ...code, seconds: code.seconds - 1 };
      if (code.seconds > 0) return tell(code);
      code.seconds = code.period;
      const next = await ask({ type: "manage", ask: { call: "item", id: item.id } });
      if (next.code) tell((code = next.code));
    }, 1000);
    const take = small("copy", `${text("copy")} ${text("totp")}`, async () => {
      const result = await manage({ call: "value", id: item.id, field: "totp" });
      if (result) await copy(result.value);
    });
    return make("div", { className: "field" }, make("div", {}, make("span", { textContent: text("totp") }), words), left, take);
  }

  function sharesOf(id) {
    const rows = now.agents.map((agent) => {
      const given = agent.shares.find((share) => share.item === id);
      const how = make("select", { ariaLabel: agent.name });
      for (const [value, words] of [["no", "shareNo"], ["ask", "shareAsk"], ["auto", "shareAuto"]]) {
        how.append(make("option", { value, textContent: text(words), selected: value === (given?.how ?? "no") }));
      }
      const browser = make("input", { type: "checkbox", checked: !!given?.browser, disabled: !given });
      const change = async () => {
        how.disabled = browser.disabled = true;
        const call = { call: "share", item: id, agent: agent.id, how: how.value, browser: how.value !== "no" && browser.checked };
        await manage(call);
        if (now.chosen === id) await show(id);
      };
      how.addEventListener("change", change);
      browser.addEventListener("change", change);
      return make(
        "div",
        { className: "field" },
        make("div", {}, make("span", { className: "value", textContent: agent.name })),
        make("label", { className: "check" }, browser, text("shareBrowser")),
        how,
      );
    });
    return make("div", { className: "group" }, ...rows);
  }

  async function edit(id) {
    const draft = id ? await manage({ call: "draft", id }) : { id: "", login: true };
    if (!draft) return;
    main.classList.add("chosen");
    const inputs = {};
    const field = (name, label, properties = {}, extra = null) => {
      const { tag = "input", ...rest } = properties;
      inputs[name] = make(tag, { ...(tag === "input" && { type: "text" }), value: draft[name] ?? "", spellcheck: false, autocomplete: "off", ...rest });
      return make("label", { className: "field" }, text(label), extra ? make("div", { className: "with" }, inputs[name], extra) : inputs[name]);
    };
    const strong = small("flash", text("generate"), async (event) => {
      event.preventDefault();
      const made = await manage({ call: "generate" });
      if (made) inputs.password.value = made.password;
    });
    const addresses = make("div", { className: "fields addresses" });
    const address = ({ url, rule } = { url: "", rule: "site" }) => {
      const input = make("input", { type: "text", value: url, inputMode: "url", ariaLabel: text("url"), spellcheck: false, autocomplete: "off" });
      const which = make("select", { ariaLabel: text("rule") });
      for (const one of ["site", "host", "path", "exact", "never"]) {
        which.append(make("option", { value: one, textContent: text(`rule_${one}`), selected: one === rule }));
      }
      addresses.append(make("div", { className: "with" }, input, which));
      return input;
    };
    for (const one of draft.addresses?.length ? draft.addresses : [undefined]) address(one);
    const login = make(
      "div",
      { className: "fields", hidden: !draft.login },
      field("username", "username"),
      field("password", "password", {}, strong),
      field("totp", "totpSetup"),
    );
    const kind = make("select", { ariaLabel: text("kind") });
    kind.append(make("option", { value: "login", textContent: text("kindLogin") }), make("option", { value: "note", textContent: text("kindNote") }));
    kind.addEventListener("change", () => {
      draft.login = kind.value === "login";
      login.hidden = !draft.login;
    });
    const save = make("button", { type: "submit", className: "wide main", textContent: text("save") });
    const form = make(
      "form",
      { className: "fields" },
      make("div", { className: "top" }, make("h1", { textContent: text(id ? "edit" : "addItem") }), id ? null : kind),
      field("name", "itemName", { required: true }),
      login,
      make("div", { className: "field" }, text("url"), addresses, make("div", {}, button("link", text("addAddress"), () => address().focus()))),
      field("notes", "notes", { tag: "textarea" }),
      make("div", { className: "end" }, button("wide", text("cancel"), () => show(id)), save),
    );
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      save.disabled = true;
      const values = Object.fromEntries(Object.entries(inputs).map(([name, input]) => [name, input.value]));
      const rows = [...addresses.children].map(({ children: [url, rule] }) => ({ url: url.value, rule: rule.value }));
      const done = await manage({ call: "save", draft: { ...draft, ...values, addresses: rows } });
      save.disabled = false;
      if (!done) return;
      now.chosen = done.id;
      now.query = "";
      say(text("saved"));
      await items();
    });
    detail.replaceChildren(form);
    inputs.name.focus();
  }

  // --- agents ----------------------------------------------------------------------

  async function agents() {
    const found = await manage({ call: "agents" });
    if (!found || now.page !== "agents") return;
    now.agents = found.agents;
    const name = make("input", { type: "text", required: true, placeholder: text("agentName"), ariaLabel: text("agentName"), autocomplete: "off" });
    const add = make("form", { className: "top" }, name, make("button", { type: "submit", className: "wide main", textContent: text("addAgent") }));
    add.addEventListener("submit", async (event) => {
      event.preventDefault();
      const made = await manage({ call: "add_agent", name: name.value });
      if (made) code(name.value.trim(), made.code);
    });
    const rows = now.agents.map((agent) =>
      make(
        "div",
        { className: "field" },
        make("div", {}, make("span", { className: "value", textContent: agent.name }), make("span", { textContent: text("agentItems", `${agent.shares.length}`) })),
        sure("wide", text("moveAgent"), async () => {
          const made = await manage({ call: "move_agent", id: agent.id });
          if (made) code(agent.name, made.code);
        }),
        sure("wide danger", text("delete"), async () => {
          if (await manage({ call: "remove_agent", id: agent.id })) await agents();
        }),
      ),
    );
    main.className = "single";
    main.replaceChildren(
      make("h1", { textContent: text("agents") }),
      make("p", { textContent: text("noAgentsHint") }),
      add,
      rows.length ? make("div", { className: "group" }, ...rows) : empty("person", text("noAgents")),
    );
  }

  function code(name, value) {
    const command = `hv agent join --server ${now.account.server}`;
    const line = (words) => make("div", { className: "field" }, make("div", {}, make("code", { className: "value", textContent: words })), small("copy", text("copy"), () => copy(words)));
    main.className = "single";
    main.replaceChildren(
      make("h1", { textContent: text("agentCode", name) }),
      make("p", { textContent: text("agentCodeHint") }),
      make("div", { className: "group" }, line(command), line(value)),
      make("div", { className: "end" }, button("wide main", text("doneButton"), () => go("agents"))),
    );
  }

  // --- the account --------------------------------------------------------------------

  async function account() {
    const [found, steps] = [await manage({ call: "mail" }), await tell({ type: "second" })];
    if (!found || !steps || now.page !== "account") return;
    const { second, site } = steps;
    const row = (title, hint, ...buttons) =>
      make("div", { className: "field" }, make("div", {}, make("span", { className: "value", textContent: title }), make("span", { textContent: hint })), ...buttons);
    const press = (key, label, work) => make("button", { type: "button", className: "wide", textContent: text(key), label, onclick: work });
    const turn = (on, title, work) => press(on ? "turnOff" : "turnOn", `${text(on ? "turnOff" : "turnOn")} ${title}`, work);
    const off = (title, change) => () => confirm({ title, hint: text("confirmHint"), action: text("turnOff"), change: () => change });

    const mail = row(text("mail"), found.email ?? text(found.on ? "mailHint" : "noMail"), found.on ? press(found.email ? "change" : "add", null, () => setMail(found.email)) : null);
    const totp = row(
      text("authenticator"),
      text(second.totp ? "isOn" : "totpHint"),
      turn(second.totp, text("authenticator"), second.totp ? off(text("authenticator"), { do: "remove_totp" }) : addTotp),
    );
    const canMail = second.mail || (found.on && found.email);
    const byMail = row(
      text("mailWay"),
      text(second.mail ? "isOn" : canMail ? "mailWayHint" : "mailFirst"),
      canMail
        ? turn(second.mail, text("mailWay"), second.mail
            ? off(text("mailWay"), { do: "set_mail", on: false })
            : () => confirm({ title: text("mailWay"), hint: text("mailTo", found.email), action: text("turnOn"), change: () => ({ do: "set_mail", on: true }) }))
        : null,
    );
    const passkey = row("Passkey", text(site ? "passkeyHint" : "passkeyNeeds"), site ? press("addPasskey", null, () => addPasskey(steps)) : null);
    const keys = second.passkeys.map(({ id, name }) =>
      row(name, "Passkey", press("delete", `${text("delete")} ${name}`, () =>
        confirm({ title: `${text("delete")} ${name}`, hint: text("confirmHint"), action: text("delete"), change: () => ({ do: "remove_passkey", id }) }))),
    );
    const isOn = second.totp || second.mail || keys.length > 0;
    const backup = isOn
      ? row(text("backupCodes"), text("backupLeft", `${second.backup_left}`), press("newCodes", null, () =>
          confirm({ title: text("backupCodes"), hint: text("oldCodesStop"), action: text("newCodes"), change: () => ({ do: "new_backup_codes" }) })))
      : null;
    main.className = "single";
    main.replaceChildren(
      make("h1", { textContent: text("accountPage") }),
      make("div", { className: "group" }, mail),
      make("h2", { textContent: text("twoStep") }),
      make("p", { textContent: text("twoStepHint") }),
      make("div", { className: "group" }, ...[totp, passkey, ...keys, byMail, backup].filter(Boolean)),
    );
  }

  const field = (label, properties) => {
    const input = make("input", { type: "text", required: true, spellcheck: false, autocomplete: "off", ...properties });
    return [make("label", { className: "field" }, label, input), input];
  };

  /** A page with one form. It goes back to the account when it is done. */
  function step({ title, hint, parts, action, submit }) {
    const go_ = make("button", { type: "submit", className: "wide main", textContent: action });
    const made = make("form", { className: "fields" }, ...parts, make("div", { className: "end" }, button("wide", text("cancel"), () => go("account")), go_));
    made.addEventListener("submit", async (event) => {
      event.preventDefault();
      if (go_.disabled) return;
      go_.disabled = true;
      say("");
      await submit();
      go_.disabled = false;
    });
    main.replaceChildren(make("h1", { textContent: title }), make("p", { textContent: hint }), made);
    made.querySelector("input")?.focus();
  }

  /** Changing two-step login takes the master password. */
  function confirm({ title, hint, action, change, parts = [] }) {
    const [row, password] = field(text("master"), { type: "password", autocomplete: "current-password" });
    step({
      title,
      hint,
      action,
      parts: [...parts, row],
      submit: async () => {
        const wanted = await change();
        if (!wanted) return;
        const done = await tell({ type: "change-second", password: password.value, change: wanted });
        if (!done) return;
        if (done.codes.length) return backupCodes(done.codes);
        await go("account");
        say(text("saved"));
      },
    });
  }

  async function addTotp() {
    const setup = await tell({ type: "new-totp" });
    if (!setup) return;
    const side = setup.qr.length + 8;
    const picture = make("canvas", { width: side, height: side, className: "qr", role: "img", label: text("qrCode") });
    const pen = picture.getContext("2d");
    pen.fillStyle = "#fff";
    pen.fillRect(0, 0, side, side);
    pen.fillStyle = "#000";
    setup.qr.forEach((row, y) => row.forEach((dark, x) => dark && pen.fillRect(x + 4, y + 4, 1, 1)));
    const [row, code] = field(text("sixDigits"), { inputMode: "numeric", autocomplete: "one-time-code" });
    const secret = make("code", { className: "secret", ariaHidden: "true", textContent: setup.secret.match(/.{1,4}/g).join(" ") });
    confirm({
      title: text("authenticator"),
      hint: text("totpSteps"),
      action: text("turnOn"),
      parts: [picture, secret, row],
      change: () => ({ do: "set_totp", secret: setup.secret, code: code.value }),
    });
  }

  function addPasskey({ second, site, user, name }) {
    const [row, called] = field(text("passkeyName"), { placeholder: "YubiKey" });
    confirm({
      title: text("addPasskey"),
      hint: text("passkeyHint"),
      action: text("addPasskey"),
      parts: [row],
      change: async () => {
        try {
          const made = await passkeys.make({ site, user, name, known: second.passkeys });
          return { do: "add_passkey", name: called.value, ...made };
        } catch {
          say(text("noPasskey"), true);
        }
      },
    });
  }

  function backupCodes(codes) {
    main.replaceChildren(
      make("h1", { textContent: text("backupCodes") }),
      make("p", { textContent: text("backupHint") }),
      make("output", { className: "code codes", ariaHidden: "true", textContent: codes.join("\n") }),
      make("div", { className: "end" }, button("wide", text("copy"), () => copy(codes.join("\n"))), button("wide main", text("stored"), () => go("account"))),
    );
  }

  function setMail(known) {
    const [row, email] = field(text("mail"), { type: "email", value: known ?? "", autocomplete: "email" });
    step({
      title: text("mail"),
      hint: text("mailHint"),
      action: text("sendCode"),
      parts: [row],
      submit: async () => {
        if (await manage({ call: "set_mail", email: email.value })) mailCode(email.value);
      },
    });
  }

  /** The address counts once the code sent there comes back. */
  function mailCode(email) {
    const [row, code] = field(text("mailedCode"), { autocomplete: "one-time-code" });
    step({
      title: text("mail"),
      hint: text("mailSent", email),
      action: text("confirm"),
      parts: [row],
      submit: async () => {
        if (!(await manage({ call: "confirm_mail", code: code.value }))) return;
        await go("account");
        say(text("saved"));
      },
    });
  }

  // --- start ------------------------------------------------------------------------

  let state = "";
  async function start() {
    const found = await ask({ type: "status" });
    state = found.state;
    const alone = (...parts) => {
      document.body.classList.add("alone");
      view.replaceChildren(...parts);
    };
    if (state === "unpaired") return location.replace("setup.html");
    if (found.by === "app") return alone(empty("open", text("useApp"), text("useAppHint"), button("wide", text("open"), () => ask({ type: "show" }))));
    if (state === "locked") {
      // Nothing of the vault stays on the page.
      Object.assign(now, { items: [], agents: [], query: "" });
      list.replaceChildren();
      detail.replaceChildren();
      const form = globalThis.homeVaultUnlock(start);
      alone(make("div", { className: "unlock" }, logo(), make("h1", { textContent: text("locked") }), form));
      return form.querySelector("input").focus();
    }
    if (state !== "open") return alone(empty("dismiss", "Home Vault", trouble(found), button("wide", text("back"), start)));
    document.body.classList.remove("alone");
    now.account = await ask({ type: "account" });
    view.replaceChildren(nav, main, status);
    await go(now.page);
  }

  // It can lock while the page is open.
  setInterval(async () => {
    if (state !== "open") return;
    const found = await ask({ type: "status" });
    if (found.state !== "open") start();
  }, 5000);
  start();
})();
