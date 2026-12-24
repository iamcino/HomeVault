// Small parts that the windows and the list in pages have in common.

globalThis.homeVault = (() => {
  // Fluent UI System Icons, MIT licence.
  const glyphs = {
    key: "M15 6a1 1 0 1 1-2 0 1 1 0 0 1 2 0m-2.5-4a5.45 5.45 0 0 0-5.38 6.67q.08.42-.14.64l-4.54 4.54A1.5 1.5 0 0 0 2 14.91v1.59c0 .83.67 1.5 1.5 1.5h2c.83 0 1.5-.67 1.5-1.5V16h1a1 1 0 0 0 1-1v-1h1a1 1 0 0 0 1-1v-.18q.75.19 1.5.18c3.08 0 5.5-2.42 5.5-5.5S15.58 2 12.5 2M8 7.5C8 4.98 9.98 3 12.5 3S17 4.98 17 7.5 15.02 12 12.5 12q-1 .01-1.78-.35a.5.5 0 0 0-.72.45v.9H9a1 1 0 0 0-1 1v1H7a1 1 0 0 0-1 1v.5a.5.5 0 0 1-.5.5h-2a.5.5 0 0 1-.5-.5v-1.59a.5.5 0 0 1 .15-.35l4.54-4.54c.43-.43.52-1.04.4-1.56Q8 8 8 7.5",
    person: "M10 2a4 4 0 1 0 0 8 4 4 0 0 0 0-8M7 6a3 3 0 1 1 6 0 3 3 0 0 1-6 0m-2 5a2 2 0 0 0-2 2c0 1.7.83 2.97 2.13 3.8A9 9 0 0 0 10 18c1.85 0 3.58-.39 4.87-1.2A4.4 4.4 0 0 0 17 13a2 2 0 0 0-2-2zm-1 2a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1c0 1.3-.62 2.28-1.67 2.95A8 8 0 0 1 10 17a8 8 0 0 1-4.33-1.05A3.4 3.4 0 0 1 4 13",
    copy: "M7 7H5a2 2 0 0 0-2 2v6c0 1.1.9 2 2 2h4a2 2 0 0 0 2-2h1a3 3 0 0 1-3 3H5a3 3 0 0 1-3-3V9a3 3 0 0 1 3-3h2zm8-5a3 3 0 0 1 3 3v6a3 3 0 0 1-3 3h-4a3 3 0 0 1-3-3V5a3 3 0 0 1 3-3zm-4 1a2 2 0 0 0-2 2v6c0 1.1.9 2 2 2h4a2 2 0 0 0 2-2V5a2 2 0 0 0-2-2z",
    history: "M10 4a6 6 0 1 1-5.98 5.54.5.5 0 1 0-1-.08L3 10a7 7 0 1 0 2-4.9V3.5a.5.5 0 0 0-1 0v3c0 .28.22.5.5.5h3a.5.5 0 0 0 0-1H5.53c1.1-1.23 2.7-2 4.47-2m0 2.5a.5.5 0 0 0-1 0v4c0 .28.22.5.5.5h3a.5.5 0 0 0 0-1H10z",
    add: "M10 2.5c.28 0 .5.22.5.5v6.5H17a.5.5 0 0 1 0 1h-6.5V17a.5.5 0 0 1-1 0v-6.5H3a.5.5 0 0 1 0-1h6.5V3c0-.28.22-.5.5-.5",
    lock: "M10 1a4 4 0 0 1 4 4v2.05a2.5 2.5 0 0 1 2 2.45v6a2.5 2.5 0 0 1-2.5 2.5h-7A2.5 2.5 0 0 1 4 15.5v-6c0-1.2.86-2.22 2-2.45V5a4 4 0 0 1 4-4M6.5 8C5.67 8 5 8.67 5 9.5v6c0 .83.67 1.5 1.5 1.5h7c.83 0 1.5-.67 1.5-1.5v-6c0-.83-.67-1.5-1.5-1.5zm3.5 3.5a1 1 0 1 1 0 2 1 1 0 0 1 0-2M10 2a3 3 0 0 0-3 3v2h6V5a3 3 0 0 0-3-3",
    open: "M6 4a2 2 0 0 0-2 2v8c0 1.1.9 2 2 2h8a2 2 0 0 0 2-2v-2.5a.5.5 0 0 1 1 0V14a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3h2.5a.5.5 0 0 1 0 1zm5-.5c0-.28.22-.5.5-.5h5c.28 0 .5.22.5.5v5a.5.5 0 0 1-1 0V4.7l-4.15 4.15a.5.5 0 0 1-.7-.7L15.29 4H11.5a.5.5 0 0 1-.5-.5",
    flash: "M6.2 2.77C6.31 2.31 6.73 2 7.2 2h5.25c.73 0 1.24.71 1 1.4L12.22 7h2.56c.95 0 1.4 1.14.77 1.81l-8.68 8.86c-.76.79-2.06.06-1.8-1L6.23 12H4.96c-.7 0-1.21-.68-1.02-1.36zM7.2 3a.1.1 0 0 0-.06.05L4.9 10.92q0 .07.06.08h1.91a.5.5 0 0 1 .49.62l-1.33 5.3v.04l.03.03.04.01h.01l.03-.02 8.68-8.86.01-.03v-.05l-.03-.03-.03-.01H11.5a.5.5 0 0 1-.47-.67l1.5-4.25a.06.06 0 0 0-.07-.08z",
    dismiss: "m4.09 4.22.06-.07a.5.5 0 0 1 .63-.06l.07.06L10 9.29l5.15-5.14a.5.5 0 0 1 .63-.06l.07.06c.18.17.2.44.06.63l-.06.07L10.71 10l5.14 5.15c.18.17.2.44.06.63l-.06.07a.5.5 0 0 1-.63.06l-.07-.06L10 10.71l-5.15 5.14a.5.5 0 0 1-.63.06l-.07-.06a.5.5 0 0 1-.06-.63l.06-.07L9.29 10 4.15 4.85a.5.5 0 0 1-.06-.63l.06-.07z",
    mail: "M15.5 4A2.5 2.5 0 0 1 18 6.5v8a2.5 2.5 0 0 1-2.5 2.5h-11A2.5 2.5 0 0 1 2 14.5v-8A2.5 2.5 0 0 1 4.5 4zM17 7.96l-6.75 3.97a.5.5 0 0 1-.42.04l-.08-.04L3 7.96v6.54c0 .83.67 1.5 1.5 1.5h11c.83 0 1.5-.67 1.5-1.5zM15.5 5h-11C3.67 5 3 5.67 3 6.5v.3l7 4.12 7-4.12v-.3c0-.83-.67-1.5-1.5-1.5",
    checkmark: "M3.37 10.17a.5.5 0 0 0-.74.66l4 4.5c.19.22.52.23.72.02l10.5-10.5a.5.5 0 0 0-.7-.7L7.02 14.27z",
    link: "M8 6a.5.5 0 0 1 .09 1H6a3 3 0 0 0-.2 6H8a.5.5 0 0 1 .09 1H6a4 4 0 0 1-.22-8H8m6 0a4 4 0 0 1 .22 8H12a.5.5 0 0 1-.09-1H14a3 3 0 0 0 .2-6H12a.5.5 0 0 1-.09-1H14M6 9.5h8a.5.5 0 0 1 .09 1H6a.5.5 0 0 1-.09-1z"
  };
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

  function drawing(size, ...paths) {
    const svg = document.createElementNS(SVG, "svg");
    svg.setAttribute("viewBox", `0 0 ${size} ${size}`);
    svg.setAttribute("aria-hidden", "true");
    for (const [d, className] of paths) {
      const path = document.createElementNS(SVG, "path");
      path.setAttribute("d", d);
      if (className) path.setAttribute("class", className);
      svg.append(path);
    }
    return svg;
  }

  const icon = (name) => drawing(20, [glyphs[name]]);

  /** The house and its keyhole, without the tile around it. */
  const logo = () => {
    const svg = drawing(
      340,
      ["M147 9a36 36 0 0 1 46 0L318 113a40 40 0 0 1 14 31V277a50 50 0 0 1-50 50H58a50 50 0 0 1-50-50V144a40 40 0 0 1 14-31Z", "house"],
      ["M170 138.600a41.600 41.600 0 0 1 20.800 77.600l14.400 57.600a9.600 9.600 0 0 1-9.600 12h-51.200a9.600 9.600 0 0 1-9.600-12l14.400-57.600a41.600 41.600 0 0 1 20.800-77.600Z", "hole"],
    );
    svg.classList.add("logo");
    return svg;
  };

  const ask = async (message) => {
    try {
      return (await chrome.runtime.sendMessage(message)) ?? { failed: "" };
    } catch {
      // The extension was updated or removed under this page.
      return { gone: true };
    }
  };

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
      "give the agent a name": "noName",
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

  return { text, make, icon, logo, ask, trouble, passkeys };
})();
