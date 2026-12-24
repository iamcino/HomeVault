// The first page: log in to the person's own server, make an account there, or
// use the vault of the app on this computer.

(() => {
  const { text, make, icon, logo, ask, trouble } = globalThis.homeVault;
  const view = document.getElementById("window");
  document.documentElement.lang = chrome.i18n.getUILanguage();
  /** Stays when people go from one form to another. */
  const known = { server: "", name: "" };

  const link = (words, press) =>
    make("button", { type: "button", className: "link", textContent: words, onclick: press });
  const header = (title, hint) =>
    make("div", {}, logo(), make("h1", { textContent: title }), make("p", { textContent: hint }));

  /** `fields` maps names to labels and what kind of field it is. */
  function form({ title, hint, fields, action, check, submit, links }) {
    const inputs = {};
    const why = make("p", { className: "trouble", role: "alert" });
    const go = make("button", { type: "submit", className: "wide main", textContent: action });
    const rows = Object.entries(fields).map(([name, [label, properties]]) => {
      const { tag = "input", ...rest } = properties;
      inputs[name] = make(tag, { required: true, value: known[name] ?? "", spellcheck: false, ...rest });
      return make("label", { className: "field" }, label, inputs[name]);
    });
    const made = make("form", { className: "fields" }, ...rows, why, make("div", { className: "end" }, go));
    made.addEventListener("submit", async (event) => {
      event.preventDefault();
      if (go.disabled) return;
      const values = Object.fromEntries(Object.entries(inputs).map(([name, input]) => [name, input.value]));
      if ("server" in values) {
        const server = values.server.trim();
        values.server = /^https?:\/\//.test(server) ? server : `https://${server}`;
      }
      for (const name in known) known[name] = values[name] ?? known[name];
      why.textContent = check?.(values) ?? "";
      if (why.textContent) return;
      go.disabled = true;
      const result = await submit(values);
      go.disabled = false;
      why.textContent = result ?? "";
    });
    view.replaceChildren(header(title, hint), made, make("footer", {}, ...links));
    (Object.values(inputs).find((input) => !input.value) ?? go).focus();
  }

  const server = [text("server"), { type: "text", inputMode: "url", autocomplete: "url", placeholder: "https://vault.example.com" }];
  const name = [text("account"), { type: "text", autocomplete: "username" }];

  const login = () =>
    form({
      title: text("setupTitle"),
      hint: text("setupHint"),
      fields: { server, name, password: [text("master"), { type: "password", autocomplete: "current-password" }] },
      action: text("login"),
      submit: async (values) => {
        const result = await ask({ type: "login", values });
        if (result.state !== "open") return trouble(result);
        done();
      },
      links: [link(text("forgot"), forgot), link(text("newAccount"), register), link(text("noServer"), pair)],
    });

  /** Two codes set a new master password. This is about the first one. */
  const forgot = () =>
    form({
      title: text("resetTitle"),
      hint: text("resetHint"),
      fields: { server, name },
      action: text("mailCode"),
      submit: async (values) => {
        const result = await ask({ type: "ask-reset", values });
        if (result.failed !== undefined || result.kind) return trouble(result);
        reset();
      },
      links: [link(text("haveCode"), reset), link(text("back"), () => (location.hash ? location.replace("vault.html") : login()))],
    });

  const reset = () =>
    form({
      title: text("resetTitle"),
      hint: text("resetCodes"),
      fields: {
        server,
        reset: [text("resetCode"), { type: "text", autocomplete: "one-time-code" }],
        code: [text("recovery"), { type: "text", autocomplete: "off" }],
        password: [text("newMaster"), fresh],
        again: [text("repeat"), fresh],
      },
      action: text("changePassword"),
      check: checkNew,
      submit: async ({ again, ...values }) => {
        const result = await ask({ type: "recover", values });
        if (!result.recovery) return trouble(result);
        recovery(result.recovery);
      },
      links: [link(text("back"), forgot)],
    });

  const checkNew = ({ password, again }) => {
    if ([...password].length < 12) return text("tooShort");
    return password === again ? "" : text("notSame");
  };
  const fresh = { type: "password", autocomplete: "new-password" };
  const register = () =>
    form({
      title: text("newAccount"),
      hint: text("newAccountHint"),
      fields: {
        server,
        invite: [text("invite"), { type: "text", autocomplete: "off" }],
        name,
        password: [text("master"), fresh],
        again: [text("repeat"), fresh],
      },
      action: text("createAccount"),
      check: checkNew,
      submit: async ({ again, ...values }) => {
        const result = await ask({ type: "register", values });
        if (!result.recovery) return trouble(result);
        recovery(result.recovery);
      },
      links: [link(text("haveAccount"), login)],
    });

  function recovery(code) {
    const copy = make("button", { type: "button", className: "wide", textContent: text("copy") });
    copy.onclick = async () => {
      await navigator.clipboard.writeText(code);
      copy.textContent = text("copiedShort");
    };
    const go = make("button", { type: "button", className: "wide main", textContent: text("stored"), onclick: start });
    view.replaceChildren(
      header(text("recovery"), text("recoveryHint")),
      make("output", { className: "code", textContent: code }),
      make("div", { className: "end" }, copy, go),
    );
  }

  const pair = () =>
    form({
      title: text("pairTitle"),
      hint: text("pairSteps"),
      fields: { code: [text("code"), { tag: "textarea", autocomplete: "off" }] },
      action: text("pair"),
      submit: async ({ code }) => {
        const result = await ask({ type: "pair", code });
        if (result.state === "open") return done();
        return ["unknown", "unreadable"].includes(result.state) ? text("badCode") : trouble(result);
      },
      links: [link(text("haveServer"), login)],
    });

  function done() {
    view.replaceChildren(
      make("div", { className: "empty" }, icon("checkmark"), make("h1", { textContent: text("done") }), make("p", { textContent: text("doneHint") })),
    );
  }

  async function start() {
    const { state, by } = await ask({ type: "status" });
    if (state === "unpaired") return login();
    if (state !== "locked" || by !== "server" || location.hash !== "#forgot") return done();
    Object.assign(known, await ask({ type: "account" }));
    forgot();
  }
  start();
})();
