// The master password field, for the windows where people need the vault open.

/** `passkey` where a window of the browser may come up in front of this one. */
globalThis.homeVaultUnlock = (done, { passkey = false } = {}) => {
  const { text, make, ask, trouble, passkeys } = globalThis.homeVault;
  const password = make("input", { type: "password", autocomplete: "current-password", required: true });
  const why = make("p", { className: "trouble", role: "alert" });
  const go = make("button", { type: "submit", className: "wide main", textContent: text("unlockButton") });
  const end = make("div", { className: "end" }, go);
  const form = make(
    "form",
    { className: "fields" },
    make("label", { className: "field" }, text("master"), password),
    why,
    end,
    make("button", { type: "button", className: "link", textContent: text("forgot"), onclick: () => chrome.tabs.create({ url: "setup.html#forgot" }) }),
  );
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (go.disabled) return;
    go.disabled = true;
    why.textContent = "";
    const result = await ask({ type: "unlock", password: password.value });
    go.disabled = false;
    if (result.state === "open") return done();
    why.textContent = trouble(result);
    password.select();
  });
  const offer = async () => {
    const { site, known } = await ask({ type: "passkeys-here" });
    if (!known?.length) return;
    const use = make("button", { type: "button", className: "wide", textContent: text("unlockPasskey") });
    use.onclick = async () => {
      why.textContent = "";
      const used = await passkeys.secret({ site, known }).catch(() => null);
      if (!used?.secret) return (why.textContent = text("noPasskey"));
      const result = await ask({ type: "unlock-passkey", ...used });
      if (result.state === "open") return done();
      why.textContent = trouble(result);
    };
    end.prepend(use);
  };
  if (passkey) offer();
  return form;
};
