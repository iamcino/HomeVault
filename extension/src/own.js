// What only the person has of an item: its street, its logo, the recovery
// codes and the hidden fields. Agents see none of it.

globalThis.homeVaultOwn = ({ manage, say, copy, button, copies, refresh }) => {
  const { text, make } = globalThis.homeVault;
  const DOTS = "••••••••••";

  // --- logos ------------------------------------------------------------------------

  const LARGEST = 1024 * 1024;
  const SIDE = 128;

  const picture = (blob) =>
    new Promise((resolve, reject) => {
      const image = new Image();
      image.onload = () => resolve(image);
      image.onerror = () => reject(new Error("no picture"));
      image.src = URL.createObjectURL(blob);
    });

  /** A drawing without a size of its own has none for the browser either. */
  async function sized(blob) {
    if (!blob.type.includes("svg")) return blob;
    const page = new DOMParser().parseFromString(await blob.text(), "image/svg+xml");
    const root = page.documentElement;
    if (root.localName !== "svg") throw new Error("no picture");
    const [, , w = SIDE, h = SIDE] = (root.getAttribute("viewBox") ?? "").trim().split(/[\s,]+/).map(Number);
    const large = SIDE / Math.max(w || SIDE, h || SIDE);
    if (!root.hasAttribute("viewBox") && !(parseFloat(root.getAttribute("width")) > 0)) root.setAttribute("viewBox", `0 0 ${SIDE} ${SIDE}`);
    if (root.hasAttribute("viewBox")) {
      root.setAttribute("width", (w || SIDE) * large);
      root.setAttribute("height", (h || SIDE) * large);
    }
    return new Blob([new XMLSerializer().serializeToString(page)], { type: "image/svg+xml" });
  }

  /** Gets the picture of a link once, and keeps a small copy. As an image, a
      drawing cannot run anything or fetch anything. */
  async function fetchLogo(typed) {
    const link = /^https?:\/\//i.test(typed) ? typed : `https://${typed}`;
    const answer = await fetch(link, { credentials: "omit", referrerPolicy: "no-referrer", signal: AbortSignal.timeout(20000) });
    if (!answer.ok) throw new Error("no picture");
    const blob = await answer.blob();
    if (blob.size > LARGEST) throw new Error("no picture");
    const image = await picture(await sized(blob));
    const large = Math.min(1, SIDE / Math.max(image.width, image.height));
    const canvas = make("canvas", { width: Math.max(1, Math.round(image.width * large)), height: Math.max(1, Math.round(image.height * large)) });
    canvas.getContext("2d").drawImage(image, 0, 0, canvas.width, canvas.height);
    URL.revokeObjectURL(image.src);
    return { link, picture: canvas.toDataURL("image/png").split(",")[1] };
  }

  // --- rows ------------------------------------------------------------------------------

  const change = async (id, what) => {
    if (!(await manage({ call: "change", id, change: what }))) return false;
    await refresh();
    return true;
  };

  const input = (label, properties) => make("input", { type: "text", ariaLabel: label, placeholder: label, spellcheck: false, autocomplete: "off", ...properties });

  /** Asks for something in the place of a row. */
  function ask(row, parts, save) {
    const form = make(
      "form",
      { className: "field asks" },
      make("div", { className: "asked" }, ...parts),
      // What was only opened to add something goes away again.
      button("wide", text("cancel"), () => (form.closest("[data-new]") ? form.closest("[data-new]").remove() : form.replaceWith(row))),
      make("button", { type: "submit", className: "wide main", textContent: text("save") }),
    );
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      const go = form.querySelector(".main");
      go.disabled = true;
      await save();
      go.disabled = false;
    });
    row.replaceWith(form);
    parts[0].focus();
  }

  const plain = (label, shown, ...buttons) =>
    make("div", { className: "field" }, make("div", {}, make("span", { textContent: label }), make("span", { className: "value", textContent: shown })), ...buttons);

  function street(item, streets) {
    const grouped = globalThis.homeVaultLook.isClassic();
    const which = make("select", { ariaLabel: text(grouped ? "whichGroup" : "whichStreet") }, make("option", { value: "", textContent: text(grouped ? "noGroup" : "noStreet") }));
    for (const { id, name } of streets) which.append(make("option", { value: id, textContent: name, selected: id === item.street }));
    which.addEventListener("change", () => change(item.id, { what: "street", street: which.value || null }));
    return make("div", { className: "field" }, make("div", {}, make("span", { className: "value", textContent: text(grouped ? "group" : "street") })), which);
  }

  function logo(item, fromSite) {
    const known = item.logo_link;
    const shown = known ?? text(fromSite ? "logoFromSite" : "noLogo");
    const row = plain(
      "Logo",
      shown,
      known ? button("link", text("delete"), () => change(item.id, { what: "logo", logo: null })) : null,
      globalThis.homeVaultHere ? null : button("link", text(known ? "change" : "add"), () => {
        const link = input(text("logoLink"), { value: known ?? "", inputMode: "url", required: true });
        ask(row, [link], async () => {
          const found = await fetchLogo(link.value.trim()).catch(() => null);
          if (!found) return say(text("badLogo"), true);
          if (await change(item.id, { what: "logo", logo: found })) say(text("saved"));
        });
      }),
    );
    for (const one of row.querySelectorAll("button")) one.setAttribute("aria-label", `${one.textContent} logo`);
    return row;
  }

  function hidden(item) {
    const rows = item.hidden.map((name, at) => {
      const value = async () => (await manage({ call: "hidden", id: item.id, at }))?.value;
      const edit = button("link", text("edit"), async () => {
        const known = await value();
        if (known === undefined) return;
        const typed = input(text("emptyRemoves"), { value: known, ariaLabel: name });
        ask(row, [typed], async () => {
          if (await change(item.id, { what: "hidden", at, value: typed.value })) say(text("saved"));
        });
      });
      edit.setAttribute("aria-label", `${text("edit")} ${name}`);
      const row = copies(name, value, true, edit);
      return row;
    });
    const add = make("div", { className: "field" }, make("div", {}, button("link", text("addHidden"), () => {
      const name = input(text("hiddenName"), { required: true });
      const value = input(text("hiddenValue"), { required: true });
      ask(add, [name, value], async () => {
        if (await change(item.id, { what: "add_hidden", name: name.value, value: value.value })) say(text("saved"));
      });
    })));
    return { rows, add };
  }

  /** The passwords from before, for a website that did not take the new one. */
  function old(item) {
    if (!item.old.length) return null;
    const list = make("div", { hidden: true });
    const day = new Intl.DateTimeFormat(document.documentElement.lang, { dateStyle: "medium" });
    list.append(...item.old.map((until, at) => copies(text("usedUntil", day.format(until * 1000)), async () => (await manage({ call: "old", id: item.id, at }))?.value, true)));
    const words = text("oldPasswords", `${item.old.length}`);
    const look = button("link", text("reveal"), () => {
      list.hidden = !list.hidden;
      look.textContent = text(list.hidden ? "reveal" : "hide");
    });
    return make("div", { className: "group" }, make("div", { className: "field" }, make("div", {}, make("span", { className: "value", textContent: words })), look), list);
  }

  /** The codes for when the second step is lost. Each works once. */
  function codes(item) {
    const { all, left } = item.codes;
    const box = make("div", { className: "codes-left" });
    let seen = null;
    const get = async () => (await manage({ call: "codes", id: item.id }))?.codes;
    const eye = all ? button("link", text("reveal"), async () => {
      seen = seen ? null : await get();
      eye.textContent = text(seen ? "hide" : "reveal");
      eye.setAttribute("aria-label", `${eye.textContent} ${text("recoveryCodes")}`);
      list();
    }) : null;
    eye?.setAttribute("aria-label", `${text("reveal")} ${text("recoveryCodes")}`);

    const edit = button("link", text(all ? "edit" : "add"), async () => {
      const known = all ? await get() : [];
      if (!known) return;
      const typed = make("textarea", { ariaLabel: text("recoveryCodes"), placeholder: text("pasteCodes"), value: known.map((one) => one.code).join("\n"), spellcheck: false, autocomplete: "off" });
      ask(group.querySelector(".field"), [typed], async () => {
        if (await change(item.id, { what: "codes", text: typed.value })) say(text("saved"));
      });
    });
    edit.setAttribute("aria-label", `${edit.textContent} ${text("recoveryCodes")}`);

    async function use(at) {
      const one = (seen ?? (await get()))?.[at];
      if (!one) return;
      if (!one.used) await copy(one.code);
      if (await change(item.id, { what: "used", code: one.code, used: !one.used })) say(text(one.used ? "notCrossed" : "crossed"));
    }

    function list() {
      const shown = seen ?? item.codes.used.map((used) => ({ code: DOTS, used }));
      box.replaceChildren(
        ...shown.map(({ code, used }, at) => {
          const one = make("button", { type: "button", className: "one-code", textContent: code, onclick: () => use(at) });
          one.classList.toggle("used", !!used);
          one.setAttribute("aria-label", `${seen ? code : `${at + 1}`}. ${text(used ? "takeMarkOff" : "copyAndMark")}`);
          one.title = text(used ? "takeMarkOff" : "copyAndMark");
          return one;
        }),
      );
    }
    list();
    const title = all ? text("codesLeft", `${left}`) : text("noCodes");
    const group = make("div", { className: "group" }, plain(text("recoveryCodes"), title, eye, edit), all ? box : null);
    return group;
  }

  return { street, logo, hidden, codes, old };
};
