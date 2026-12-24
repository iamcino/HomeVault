// Items that are there more than once, and the ways to deal with them.

globalThis.homeVaultTwice = ({ main, manage, say, button, small, called, labelOf, back }) => {
  const { text, make, icon } = globalThis.homeVault;
  /** Those that the person wants apart, by the numbers of their items. */
  const apart = {
    all: () => JSON.parse(localStorage.apart ?? "[]"),
    has: (ids) => apart.all().some((known) => ids.every((id) => known.includes(id))),
    add: (ids) => (localStorage.apart = JSON.stringify([...apart.all(), ids])),
  };
  const FIELDS = ["username", "password", "totp", "notes", "holder", "number", "expiry_month", "expiry_year", "code"];
  const names = () => Object.fromEntries(FIELDS.map((field) => [field, text("otherCopy", labelOf(field))]));
  let at = 0;
  let seen = false;

  async function show() {
    const found = await manage({ call: "twice" });
    if (!found) return;
    const groups = found.groups.filter((group) => !apart.has(group.ids));
    if (at >= groups.length) at = 0;
    const undo = found.undo
      ? button("wide", text("undo"), async () => {
          if (await manage({ call: "take_back" })) say(text("undone"));
          await show();
        })
      : null;
    const close = button("wide", text("doneButton"), back);
    main.className = "single";
    if (!groups.length) {
      main.replaceChildren(make("div", { className: "empty" }, icon("check"), make("h1", { textContent: text("noTwice") })), make("div", { className: "end" }, undo, close));
      return;
    }
    const group = groups[at];
    let keep = group.copies[0].id;

    const copies = await Promise.all(group.copies.map(copyOf));
    const one = async (named, said) => {
      for (const press of main.querySelectorAll("button")) press.disabled = true;
      if (await manage({ call: "make_one", group: group.ids, keep, names: named ? names() : null })) say(text(said));
      await show();
    };
    async function copyOf(copy, number) {
      const more = copy.more.map((name) => text({ codes: "recoveryCodes", hidden: "hiddenFields" }[name] ?? name));
      const lines = [copy.about, copy.sites, more.join(" · "), copy.agents.length ? `${text("canUseIt")} ${copy.agents.map(called).join(", ")}` : ""];
      if (seen && copy.secret) lines.splice(1, 0, (await manage({ call: "value", id: copy.id, field: copy.secret }))?.value);
      const choice = make("input", { type: "radio", name: "keep", checked: number === 0, onchange: () => (keep = copy.id) });
      return make("label", { className: "pick wraps" }, choice, make("div", {}, make("b", { textContent: copy.name }), ...lines.filter(Boolean).map((line) => make("span", { textContent: line }))));
    }

    main.replaceChildren(
      make("div", { className: "top" }, make("h1", { textContent: text("tidyUp") }), make("span", { className: "quiet", textContent: text("groupOf", `${at + 1}`, `${groups.length}`) })),
      make("p", { textContent: text(group.same ? "copiesAgree" : "copiesDiffer") }),
      make("div", { className: "group", role: "radiogroup", ariaLabel: text("mainCopy") }, ...copies),
      make(
        "div",
        { className: "row wrap" },
        button("link", text(seen ? "hidePasswords" : "showPasswords"), () => {
          seen = !seen;
          show();
        }),
        groups.length > 1
          ? button("link", text("later"), () => {
              at = (at + 1) % groups.length;
              show();
            })
          : null,
      ),
      make("p", { textContent: text("tidyHint") }),
      make(
        "div",
        { className: "end wrap" },
        close,
        undo,
        button("wide", text("keepApart"), () => {
          apart.add(group.ids);
          show();
        }),
        button("wide", text("keepOnly"), () => one(false, "keptOne")),
        button("wide main", text("merge"), () => one(true, "merged")),
      ),
    );
  }

  return {
    has: (ids) => apart.has(ids),
    show: () => {
      at = 0;
      seen = false;
      return show();
    },
  };
};
