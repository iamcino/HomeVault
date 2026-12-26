// The first page: log in to the person's own server, make an account there, or
// use the vault of the app on this computer.

(() => {
  const { text, make, icon, logo, ask, trouble, passkeys, corner } = globalThis.homeVault;
  const view = document.getElementById("window");
  document.documentElement.lang = chrome.i18n.getUILanguage();
  /** Stays when people go from one form to another. */
  const known = { server: "", name: "" };
  /** The pages of a server are for that server only. */
  const here = globalThis.homeVaultHere;
  const toVault = () => dispatchEvent(new Event("home-vault-open", { cancelable: true })) && location.replace("vault.html");

  const link = (words, press) =>
    make("button", { type: "button", className: "link", textContent: words, onclick: press });
  const header = (title, hint) =>
    make("div", {}, logo(), make("h1", { textContent: title }), make("p", { textContent: hint }));

  const whole = (server) => (/^https?:\/\//.test(server.trim()) ? server.trim() : `https://${server.trim()}`);

  /** `fields` maps names to labels and what kind of field it is. */
  function form({ title, hint, fields, action, check, submit, links, passkey, passkeyText = "useOne", more }) {
    const inputs = {};
    const why = make("p", { className: "trouble", role: "alert" });
    const go = make("button", { type: "submit", className: "wide main", textContent: action });
    const use = passkey ? make("button", { type: "button", className: "wide", textContent: text(passkeyText), onclick: () => passkey(why, inputs) }) : null;
    const asked = Object.entries(fields).filter(([name]) => !here || name !== "server");
    const rows = asked.map(([name, [label, properties]]) => {
      const { tag = "input", ...rest } = properties;
      inputs[name] = make(tag, { required: true, value: known[name] ?? "", spellcheck: false, ...rest });
      return make("label", { className: "field" }, label, inputs[name]);
    });
    const made = make("form", { className: "fields" }, ...rows, more, why, make("div", { className: "end" }, use, action ? go : null));
    made.addEventListener("submit", async (event) => {
      event.preventDefault();
      if (go.disabled) return;
      const values = Object.fromEntries(Object.entries(inputs).map(([name, input]) => [name, input.value]));
      if (here) {
        values.server = here;
      } else if ("server" in values) {
        values.server = whole(values.server);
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
    (Object.values(inputs).find((input) => !input.value) ?? (action ? go : use)).focus();
  }

  const server = [text("server"), { type: "text", inputMode: "url", autocomplete: "url", placeholder: "https://vault.example.com" }];
  const name = [text("account"), { type: "text", autocomplete: "username" }];

  /** Only for the pages of a server, see web/browser.js. */
  function remember() {
    const on = make("input", { type: "checkbox", id: "remember", checked: !!localStorage.remember });
    on.addEventListener("change", () => (on.checked ? (localStorage.remember = "1") : localStorage.removeItem("remember")));
    return make("div", { className: "field turns" }, make("div", {}, make("label", { htmlFor: "remember", textContent: text("remember") }), make("p", { textContent: text("rememberHint") })), on);
  }

  const login = () =>
    form({
      title: text("setupTitle"),
      hint: text("setupHint"),
      fields: { server, name, password: [text("master"), { type: "password", autocomplete: "current-password" }] },
      action: text("login"),
      submit: async (values) => {
        const result = await ask({ type: "login", values });
        return loggedIn(result, values.password);
      },
      // A server that is only a number cannot have passkeys.
      passkey: (!here || passkeys.site(here)) && byPasskey,
      passkeyText: "loginPasskey",
      more: here ? remember() : null,
      links: [link(text("forgot"), forgot), link(text("newAccount"), register), ...(here ? [] : [link(text("noServer"), pair)])],
    });

  /** Neither the name nor the password: the passkey knows whose it is, and
      gives the secret that opens the vault. */
  async function byPasskey(why, inputs) {
    if (inputs.server && !inputs.server.reportValidity()) return;
    const server = here ?? whole(inputs.server.value);
    known.server = server;
    const site = passkeys.site(server);
    why.textContent = site ? "" : text("passkeyNeeds");
    if (!site) return;
    const { challenge, ...rest } = await ask({ type: "start-passkey", server });
    if (!challenge) return (why.textContent = trouble(rest));
    const used = await passkeys.login({ challenge, site }).catch(() => null);
    if (!used) return (why.textContent = text("noPasskey"));
    if (!used.secret) return (why.textContent = text("passkeyAlone"));
    why.textContent = loggedIn(await ask({ type: "login-passkey", values: { server, challenge, ...used } })) ?? "";
  }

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
      links: [link(text("haveCode"), reset), link(text("back"), () => (location.hash ? toVault() : login()))],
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
        recovery(result.recovery, result.half && (() => second(result.half, values.password)));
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

  function loggedIn(result, password) {
    if (result.state === "second") return second(result.half, password);
    if (result.state !== "open") return trouble(result);
    done();
  }

  /** What the server wants to know besides the password. */
  function second(half, password, wanted) {
    const { step } = half;
    const way = wanted ?? (step.totp ? "totp" : step.mail ? "mail" : "backup");
    const go = (to) => () => second(half, password, to);
    const send = async (proof) => loggedIn(await ask({ type: "finish-login", half, password, proof }), password);
    const others = [
      step.totp && way !== "totp" && link(text("authenticator"), go("totp")),
      step.mail && way !== "mail" && link(text("mailWay"), go("mail")),
      step.backup && way !== "backup" && link(text("backupCode"), go("backup")),
      link(text("back"), login),
    ].filter(Boolean);
    const usePasskey = async (why) => {
      try {
        why.textContent = "";
        why.textContent = (await send({ way: "passkey", ...(await passkeys.use(step)) })) ?? "";
      } catch {
        why.textContent = text("noPasskey");
      }
    };
    const passkey = step.passkeys.length > 0 && usePasskey;
    const shared = { title: text("secondTitle"), links: others, passkey };
    if (way === "mail") {
      return form({
        ...shared,
        hint: text("mailTo", step.mail),
        fields: {},
        action: text("sendCode"),
        submit: async () => {
          const result = await ask({ type: "send-login-code", half });
          if (result.failed !== undefined) return trouble(result);
          form({
            ...shared,
            hint: text("mailSent", step.mail),
            fields: { code: [text("sixDigits"), { type: "text", inputMode: "numeric", autocomplete: "one-time-code" }] },
            action: text("login"),
            submit: ({ code }) => send({ way: "mail", code }),
          });
        },
      });
    }
    // With a passkey and no codes left there is nothing to type.
    const typed = way === "totp" || step.backup;
    form({
      ...shared,
      hint: text(way === "totp" ? "totpAsk" : typed ? "backupAsk" : "passkeyAsk"),
      fields: typed ? { code: [text(way === "totp" ? "sixDigits" : "backupCode"), { type: "text", autocomplete: way === "totp" ? "one-time-code" : "off" }] } : {},
      action: typed ? text("login") : "",
      submit: ({ code }) => send({ way, code }),
    });
  }

  function recovery(code, next = start) {
    const copy = make("button", { type: "button", className: "wide", textContent: text("copy") });
    copy.onclick = async () => {
      await navigator.clipboard.writeText(code);
      copy.textContent = text("copiedShort");
    };
    const go = make("button", { type: "button", className: "wide main", textContent: text("stored"), onclick: next });
    view.replaceChildren(
      header(text("recovery"), text("recoveryHint")),
      make("output", { className: "code", ariaHidden: "true", textContent: code }),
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
    if (here) return toVault();
    view.replaceChildren(
      make("div", { className: "empty" }, icon("check"), make("h1", { textContent: text("done") }), make("p", { textContent: text("doneHint") })),
    );
  }

  async function start() {
    const { state, by } = await ask({ type: "status" });
    if (state === "unpaired") return login();
    if (state !== "locked" || by !== "server" || location.hash !== "#forgot") return done();
    Object.assign(known, await ask({ type: "account" }));
    forgot();
  }
  corner();
  start();
})();
