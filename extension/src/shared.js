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

  /** Browsers let an extension use the passkeys of sites that it may read. */
  const passkeys = {
    async make({ site, user, name, known }) {
      const { id, response } = await navigator.credentials.create({
        publicKey: {
          challenge: crypto.getRandomValues(new Uint8Array(32)),
          rp: { id: site, name: "Home Vault" },
          user: { id: toBytes(user), name, displayName: name },
          pubKeyCredParams: [-7, -257].map((alg) => ({ type: "public-key", alg })),
          excludeCredentials: keysOf(known),
          authenticatorSelection: { residentKey: "discouraged", userVerification: "preferred" },
        },
      });
      return { id, rp_id: site, key: toText(response.getPublicKey()) };
    },
    async use({ challenge, passkeys: known }) {
      const { id, response } = await navigator.credentials.get({
        publicKey: {
          challenge: toBytes(challenge),
          rpId: known[0].rp_id,
          allowCredentials: keysOf(known),
          userVerification: "preferred",
        },
      });
      return {
        id,
        client_data: toText(response.clientDataJSON),
        authenticator_data: toText(response.authenticatorData),
        signature: toText(response.signature),
      };
    },
  };

  return { text, make, icon, logo, wear, ask, trouble, passkeys, materials };
})();
