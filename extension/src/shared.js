// Small parts that the windows and the list in pages have in common.

globalThis.homeVault = (() => {
  const SVG = "http://www.w3.org/2000/svg";

  const text = (key, ...parts) => chrome.i18n.getMessage(key, parts);

  /** An element with properties, and what goes into it. Text is only ever text. */
  function make(tag, properties = {}, ...children) {
    const { role, label, ...rest } = properties;
    const element = Object.assign(document.createElement(tag), rest);
    if (role) element.setAttribute("role", role);
    if (label) {
      element.setAttribute("aria-label", label);
      element.title = label;
    }
    element.append(...children.filter((child) => child != null));
    return element;
  }

  /** For lists in web pages, which get only the few drawings that they need. */
  let drawings = {};
  const wear = (given) => (drawings = given);

  function icon(name, as) {
    const svg = document.createElementNS(SVG, "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("aria-hidden", "true");
    if (as) svg.dataset.as = as;
    if (globalThis.homeVaultLook) {
      globalThis.homeVaultLook.paint(svg, name);
      return svg;
    }
    (drawings[name] ?? []).forEach((d, at) => {
      const path = document.createElementNS(SVG, "path");
      path.setAttribute("d", d);
      path.setAttribute("class", ["line", "body", "pane"][at]);
      svg.append(path);
    });
    return svg;
  }

  /** The house on its tile. */
  const logo = () => make("span", { className: "logo" }, icon("house"));

  const ask = async (message) => {
    try {
      return (await chrome.runtime.sendMessage(message)) ?? { failed: "" };
    } catch {
      // The extension was updated or removed under this page.
      return { gone: true };
    }
  };

  /** The app in each material. */
  function materials() {
    const look = globalThis.homeVaultLook;
    const choices = look.offered().map((name) => {
      const input = make("input", { type: "radio", name: "material", value: name, checked: name === look.chosen() });
      input.addEventListener("change", () => look.choose(name));
      const tile = make("span", { className: "tile" }, icon("house", name));
      tile.dataset.as = name;
      return make("label", { className: "material" }, input, tile, make("span", { textContent: text(`material_${name}`) }));
    });
    return make("div", { className: "materials", role: "radiogroup", label: text("material") }, ...choices);
  }

  /** A few choices next to each other: value, words, drawing, full name. */
  function tones(label, choices, chosen, choose) {
    const all = choices.map(([value, words, glyph, name]) => {
      const input = make("input", { type: "radio", name: label, value, checked: value === chosen, ariaLabel: name ?? words });
      input.addEventListener("change", () => choose(value));
      return make("label", { className: "tone" }, input, glyph ? icon(glyph) : null, make("span", { textContent: words }));
    });
    return make("div", { className: "tones", role: "radiogroup", label }, ...all);
  }

  /** The language, and everything about the look behind one button. An extension
      speaks the language of the browser and has no choice there. */
  function appearance() {
    const look = globalThis.homeVaultLook;
    const glyphs = { light: "sun", dark: "moon", system: "screen" };
    const speak = globalThis.homeVaultSpeak;
    const languages = [["en", "EN", null, "English"], ["vi", "VI", null, "Tiếng Việt"]];
    const tone = tones(text("tone"), look.TONES.map((name) => [name, text(`tone_${name}`), glyphs[name]]), look.tone(), look.chooseTone);
    const menu = make("div", { className: "group", hidden: true }, materials(), tone);
    const open = make("button", { type: "button", className: "icon", label: text("appearance") }, icon("look"));
    const show = (on) => {
      menu.hidden = !on;
      open.ariaExpanded = `${on}`;
    };
    show(false);
    open.onclick = () => show(menu.hidden);
    const all = make("div", { className: "looks", tabIndex: -1 }, speak ? tones(text("language"), languages, chrome.i18n.getUILanguage(), speak) : null, open, menu);
    all.addEventListener("focusout", ({ relatedTarget }) => all.contains(relatedTarget) || show(false));
    all.addEventListener("keydown", (event) => {
      if (event.key !== "Escape" || menu.hidden) return;
      event.stopPropagation();
      show(false);
      open.focus();
    });
    return all;
  }

  /** The same for pages without a place for it. */
  function corner() {
    document.querySelector(".corner")?.remove();
    document.body.append(make("div", { className: "corner" }, appearance()));
  }

  /** Says what went wrong, or "" when nothing did. */
  function trouble({ failed, kind, state }) {
    const known = { password: "wrongPassword", network: "offline", logged_out: "loggedOut", code: "wrongCode" }[kind];
    if (known) return text(known);
    const said = {
      "the item was changed on another device": "changedElsewhere",
      "this is not a one-time code setup": "badTotp",
      "this server is not set up to send mail": "noMail",
      "the code is not valid or has expired": "badMailCode",
      "the code is wrong or was used already": "usedCode",
      "this login took too long, start again": "tooLate",
      "a code was sent a moment ago": "sentAlready",
      "this passkey cannot be used here": "badPasskey",
      "this passkey does not open a vault here": "passkeyAlone",
      "too many attempts, try again later": "tooMany",
      "give the item a name": "noName",
      "there are no passwords in this file that can be read": "noPasswords",
      "this file is encrypted: export it again as JSON without encryption": "closedFile",
      "the file is too large": "tooLarge",
      "give the agent a name": "noName",
      "give the street a name": "noName",
      "give the hidden field a name": "noName",
    }[failed];
    if (said) return text(said);
    if (failed !== undefined) return text("failed", failed);
    const states = { missing: "noHost", unknown: "unknown", closed: "closed", locked: "locked", unpaired: "unpaired" };
    return states[state] ? text(states[state]) : "";
  }

  // --- passkeys for logging in to the server --------------------------------------

  const toText = (from) =>
    btoa(String.fromCharCode(...new Uint8Array(from))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  const toBytes = (words) =>
    Uint8Array.from(atob(words.replace(/-/g, "+").replace(/_/g, "/")), (one) => one.charCodeAt(0));
  const keysOf = (all) => all.map(({ id }) => ({ type: "public-key", id: toBytes(id) }));

  /** For this a passkey gives a secret of its own, which opens the vault. */
  const SALT = new TextEncoder().encode("home-vault/passkey/v1");
  const wanted = { prf: { eval: { first: SALT } } };
  const secretOf = (made) => {
    const secret = made.getClientExtensionResults().prf?.results?.first;
    return secret && [...new Uint8Array(secret.buffer ?? secret)];
  };
  const CHECKED = 4;

  /** Browsers let an extension use the passkeys of sites that it may read. */
  const passkeys = {
    /** The domain that passkeys for this server belong to, if it can have any. */
    site(server) {
      const { protocol, hostname } = URL.canParse(server) ? new URL(server) : {};
      const number = /^[\d.]+$|^\[/.test(hostname);
      return (protocol === "https:" || hostname === "localhost") && !number ? hostname : null;
    },
    async make({ site, user, name, known }) {
      const made = await navigator.credentials.create({
        publicKey: {
          challenge: crypto.getRandomValues(new Uint8Array(32)),
          rp: { id: site, name: "Home Vault" },
          user: { id: toBytes(user), name, displayName: name },
          pubKeyCredParams: [-7, -257].map((alg) => ({ type: "public-key", alg })),
          excludeCredentials: keysOf(known),
          authenticatorSelection: { residentKey: "preferred", userVerification: "preferred" },
          extensions: { ...wanted, credProps: true },
        },
      });
      const { id, response } = made;
      const { prf, credProps } = made.getClientExtensionResults();
      let secret = null;
      if (prf?.enabled && credProps?.rk !== false) {
        // Without a PIN or a finger the secret would be another one.
        const checked = new Uint8Array(response.getAuthenticatorData())[32] & CHECKED;
        secret = checked && secretOf(made);
        secret ||= await passkeys.secret({ site, known: [{ id }] }).then((found) => found.secret, () => null);
      }
      return { made: { id, rp_id: site, key: toText(response.getPublicKey()) }, secret };
    },
    /** For a vault that is only locked. The secret is all that it takes. */
    async secret({ site, known }) {
      const challenge = crypto.getRandomValues(new Uint8Array(32));
      const used = await navigator.credentials.get({
        publicKey: { challenge, rpId: site, allowCredentials: keysOf(known), userVerification: "required", extensions: wanted },
      });
      return { id: used.id, secret: secretOf(used) };
    },
    /** Any passkey of the site, for logging in with nothing else. */
    async login({ challenge, site }) {
      const used = await navigator.credentials.get({
        publicKey: { challenge: toBytes(challenge), rpId: site, userVerification: "required", extensions: wanted },
      });
      return { signed: passkeys.signed(used), secret: secretOf(used) };
    },
    async use({ challenge, passkeys: known }) {
      const used = await navigator.credentials.get({
        publicKey: {
          challenge: toBytes(challenge),
          rpId: known[0].rp_id,
          allowCredentials: keysOf(known),
          userVerification: "preferred",
        },
      });
      return passkeys.signed(used);
    },
    signed({ id, response }) {
      return {
        id,
        client_data: toText(response.clientDataJSON),
        authenticator_data: toText(response.authenticatorData),
        signature: toText(response.signature),
      };
    },
  };

  return { text, make, icon, logo, wear, ask, trouble, passkeys, appearance, corner };
})();
