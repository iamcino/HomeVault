// The small window that asks before a passkey is made or used. A page cannot
// draw over it or press its buttons.

(() => {
  const { text, make, icon, logo, ask, trouble } = globalThis.homeVault;
  const view = document.getElementById("window");
  const id = Number(location.hash.slice(1));
  document.documentElement.lang = chrome.i18n.getUILanguage();

  const button = (className, words, press) =>
    make("button", { type: "button", className, textContent: words, onclick: press });
  const other = () => button("wide", text("other"), () => ask({ type: "other", id }));
  const header = (title) => make("header", {}, logo(), make("h1", { textContent: title }));

  function choices(question) {
    const { kind, items, user } = question;
    const same = (item) => item.username.toLowerCase() === user?.toLowerCase();
    const rows = items.map((item) => ({ id: item.id, title: item.username || text("noUser"), more: item.name ?? item.item }));
    let first = rows[0]?.id;
    if (kind === "create") {
      rows.push({ id: "", title: text("newItem"), more: question.site });
      first = items.find(same)?.id ?? "";
    }
    return make(
      "div",
      { className: "group scrolls", role: "radiogroup" },
      make("div", {}, ...rows.map((row) =>
        make(
          "label",
          { className: "pick" },
          make("input", { type: "radio", name: "choice", value: row.id, checked: row.id === first }),
          make("div", {}, make("b", { textContent: row.title }), make("span", { textContent: row.more })),
        ),
      )),
    );
  }

  function open(question) {
    const create = question.kind === "create";
    const why = make("p", { className: "trouble", role: "alert" });
    const go = button("wide main", text(create ? "create" : "login"), async () => {
      go.disabled = true;
      const choice = view.querySelector("input:checked")?.value ?? "";
      const result = await ask({ type: "decide", id, choice });
      if (!trouble(result)) return;
      go.disabled = false;
      if (result.state) return refresh();
      why.textContent = trouble(result);
    });
    view.replaceChildren(
      header(text(create ? "newPasskey" : "usePasskey", question.site)),
      create && question.user ? make("p", { textContent: text("newPasskeyFor", question.user) }) : "",
      make("div", {}, create ? make("h2", { textContent: text("keepIn") }) : null, choices(question), why),
      make("footer", {}, other(), go),
    );
    go.focus();
  }

  let shown = "";
  async function refresh() {
    const question = await ask({ type: "question", id });
    if (question.gone) return window.close();
    if (question.state === "open") return open(question);
    const title = text(question.kind === "create" ? "newPasskey" : "usePasskey", question.site ?? "");
    if (question.state === "locked" && question.by === "server") {
      const form = globalThis.homeVaultUnlock(refresh);
      form.querySelector(".end").prepend(other());
      view.replaceChildren(header(title), form);
      form.querySelector("input").focus();
      return;
    }
    if (question.state !== shown) {
      shown = question.state;
      const locked = question.state === "locked";
      const go = button("wide main", text(locked ? "unlock" : "open"), () => ask({ type: "show" }));
      view.replaceChildren(
        header(title),
        make(
          "div",
          { className: "empty" },
          icon("lock"),
          make("h2", { textContent: text(locked ? "locked" : "closed") }),
        ),
        make("footer", {}, other(), go),
      );
      go.focus();
    }
    setTimeout(refresh, 700);
  }
  refresh();
})();
