// The master password field, for the windows where people need the vault open.

globalThis.homeVaultUnlock = (done) => {
  const { text, make, ask, trouble } = globalThis.homeVault;
  const password = make("input", { type: "password", autocomplete: "current-password", required: true });
  const why = make("p", { className: "trouble", role: "alert" });
  const go = make("button", { type: "submit", className: "wide main", textContent: text("unlockButton") });
  const form = make(
    "form",
    { className: "fields" },
    make("label", { className: "field" }, text("master"), password),
    why,
    make("div", { className: "end" }, go),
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
  return form;
};
