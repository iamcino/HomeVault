// The page for the whole vault, for people who do not use the desktop app.

(() => {
  const { text, make, icon, logo, ask, trouble, passkeys, appearance, corner } = globalThis.homeVault;
  const view = document.getElementById("window");
  /** The pages of a server stay with it: they ask no other website, and lock
      when they are closed. */
  const here = !!globalThis.homeVaultHere;
  document.documentElement.lang = chrome.i18n.getUILanguage();

  /** There is only room for a word, and a keyboard would cover the town. */
  const onPhone = matchMedia("(max-width: 800px) and (pointer: coarse)").matches;

  /** What is on the page now. */
  const now = {
    page: "items", items: [], streets: [], same: [], twice: [], agents: [], uses: {},
    /** What is looked at: `street`, `agent` or `leaked`. Empty is everything. */
    place: {},
    chosen: null, query: "", account: null, sheet: "accountPage",
    // From before the language was changed.
    ...globalThis.homeVaultPlace,
  };
  delete globalThis.homeVaultPlace;
  /** With more items the names in the town are hard to read. */
  const CROWDED = 120;

  const manage = (call) => tell({ type: "manage", ask: call });

  /** Gives null when it did not work, and says why. */
  async function tell(message) {
    const result = await ask(message);
    const why = trouble(result);
    if (!why) return result;
    if (result.state) start();
    else say(why, true);
    return null;
  }

  const status = make("div", { role: "status" });
  let statusEnds;
  function say(message, bad = false) {
    status.textContent = message;
    status.classList.toggle("trouble", bad);
    clearTimeout(statusEnds);
    statusEnds = setTimeout(() => (status.textContent = ""), 5000);
  }

  const button = (className, words, press) =>
    make("button", { type: "button", className, textContent: words, onclick: press });
  const small = (glyph, label, press) => make("button", { type: "button", className: "icon", label, onclick: press }, icon(glyph));

  /** Asks once more, right where it was pressed. */
  function sure(className, words, press) {
    let once = false;
    const made = button(className, words, () => {
      if (once) return press();
      once = true;
      made.textContent = text("sure");
      setTimeout(() => {
        once = false;
        made.textContent = words;
      }, 4000);
    });
    return made;
  }

  const letterOf = (name) => (/[\p{L}\p{N}]/u.exec(name)?.[0] ?? "?").toUpperCase();
  const letter = (name) => make("span", { className: "letter", ariaHidden: "true", textContent: letterOf(name) });

  /** The server keeps names in small letters, with a dash where there is a space. */
  const BRANDS = ["ChatGPT", "DeepSeek", "GitHub", "GPT", "OpenAI", "OpenClaw", "OpenCode"];
  const called = (name) =>
    name
      .split(/[-_ ]+/)
      .filter(Boolean)
      .map((word) => BRANDS.find((one) => one.toLowerCase() === word.toLowerCase()) ?? word[0].toUpperCase() + word.slice(1))
      .join(" ") || name;

  /** The row takes the colour for a moment, and says it. */
  function flash(row) {
    row.classList.add("done");
    setTimeout(() => row.classList.remove("done"), 1100);
  }

  const empty = (glyph, title, hint, action) =>
    make("div", { className: "empty" }, icon(glyph), make("h2", { textContent: title }), make("p", { textContent: hint ?? "" }), action);

  async function copy(value) {
    await navigator.clipboard.writeText(value);
    say(text("copiedShort"));
  }

  // --- the frame ----------------------------------------------------------------

  const nav = make("nav");
  const main = make("main");
  const search = make("input", { type: "search", placeholder: text(onPhone ? "searchShort" : "search"), ariaLabel: text("search"), spellcheck: false, autocomplete: "off" });

  function frame() {
    const tab = (page, glyph, words) => {
      const made = small(glyph, words, () => go(now.page === page ? "items" : page));
      if (now.page === page) made.setAttribute("aria-current", "page");
      return made;
    };
    const lock = small("lock", text("lockNow"), async () => {
      await ask({ type: "lock" });
      start();
    });
    const home = make("button", { type: "button", className: "home", label: text("passwords"), onclick: () => leave() }, logo());
    const begin = async () => {
      await go("items");
      await edit(null);
    };
    const add = isClassic() ? button("wide main add", "", begin) : small("add", text("addItem"), begin);
    if (isClassic()) {
      add.append(icon("add"), make("span", { textContent: text("add") }));
      add.setAttribute("aria-label", text("addItem"));
    }
    add.classList.add("colour");
    const typed = search === document.activeElement;
    const menu = small("menu", text("menu"), async () => {
      if (now.page !== "items") await go("items");
      main.classList.toggle("menu");
    });
    menu.classList.add("narrow");
    nav.replaceChildren(
      home,
      isClassic() ? make("b", { className: "brand", textContent: "Home Vault" }) : menu,
      make("label", { className: "finder" }, icon("search"), search),
      add,
      tab("agents", "agent", text("agents")),
      tab("account", "settings", text("accountPage")),
      lock,
    );
    if (typed) search.focus();
  }

  search.addEventListener("input", async () => {
    now.query = search.value;
    if (now.page !== "items") await go("items");
    rows();
    const first = found()[0];
    if (now.query && first && !found().some((item) => item.id === now.chosen)) await show(first.id);
  });

  search.addEventListener("keydown", async (event) => {
    if (event.isComposing) return;
    const all = found();
    const at = all.findIndex((item) => item.id === now.chosen);
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const next = all[Math.min(all.length - 1, Math.max(0, at + (event.key === "ArrowDown" ? 1 : -1)))];
      if (next) await show(next.id);
      stage.querySelector("[aria-current]")?.scrollIntoView({ block: "nearest" });
    } else if (event.key === "Enter" && at >= 0) {
      detail.querySelector(".field.first .take")?.click();
    } else if (event.key === "Escape" && search.value) {
      event.preventDefault();
      search.value = now.query = "";
      rows();
    }
  });

  /** Back to the whole town. */
  function leave() {
    now.place = {};
    now.query = search.value = "";
    return go("items");
  }

  function go(page) {
    now.page = page;
    now.chosen = null;
    frame();
    return { items, agents, account, twice: () => twice.show() }[page]();
  }

  // --- items ----------------------------------------------------------------------

  const list = make("div", { className: "list" });
  const detail = make("section", { className: "detail" });
  const menu = make("aside", { className: "streets", ariaLabel: text("streets") });
  const stage = make("section", { className: "stage" });
  const DRAG = "application/x-home-vault-item";
  const town = globalThis.homeVaultTown({ enter: (id) => open(id), drop: DRAG });

  /** How many forms were opened. What comes late must not replace a form that
      somebody has begun to fill in. */
  let forms = 0;

  async function items() {
    const mine = forms;
    if (!(await load()) || now.page !== "items") return;
    main.className = "split";
    main.replaceChildren(menu, stage, detail);
    look();
    if (mine === forms) await show(now.chosen);
  }

  async function load() {
    const [found, given, used] = [await manage({ call: "items" }), await manage({ call: "agents" }), await tell({ type: "uses" })];
    if (!found || !given || !used) return false;
    Object.assign(now, { items: found.items, streets: found.streets, same: found.same_password, agents: given.agents, uses: used.uses });
    now.twice = found.twice.filter((ids) => !twice.has(ids));
    await Promise.all(now.items.map(async (item) => (item.picture = await logoOf(item))));
    const { place } = now;
    const gone = place.street ? !now.streets.some(({ id }) => id === place.street) : place.agent ? !now.agents.some(({ id }) => id === place.agent) : place.leaked && !now.items.some((item) => item.leaked);
    if (gone) now.place = {};
    return true;
  }

  /** After a change of one item, which stays open. */
  async function refresh() {
    const mine = forms;
    if (!(await load())) return;
    look();
    if (mine === forms) await show(now.chosen);
  }

  // Chromium keeps the logos of the sites that were visited, and gives them to
  // an extension without asking anyone. What it does not know looks alike.
  const logos = new Map();
  const siteLogo = async (page) => {
    const url = new URL(chrome.runtime.getURL("/_favicon/"));
    url.searchParams.set("pageUrl", page);
    url.searchParams.set("size", "64");
    const bytes = new Uint8Array(await (await fetch(url)).arrayBuffer());
    return `data:image/png;base64,${btoa(String.fromCharCode(...bytes))}`;
  };
  const hasLogos = chrome.runtime.getManifest().permissions.includes("favicon");
  const unknown = hasLogos ? siteLogo("https://home-vault.invalid/").catch(() => "") : "";
  async function logoOf(item) {
    if (item.logo) return `data:image/png;base64,${item.logo}`;
    const [saved] = item.urls;
    if (!hasLogos || !saved) return "";
    let page;
    try {
      page = new URL(saved.includes("://") ? saved : `https://${saved}`).origin;
    } catch {
      return "";
    }
    if (!page.startsWith("http")) return "";
    if (!logos.has(page)) logos.set(page, siteLogo(page).catch(() => ""));
    const found = await logos.get(page);
    return found === (await unknown) ? "" : found;
  }

  const streetOf = (item) => (now.streets.some(({ id }) => id === item.street) ? item.street : null);
  const agentsOf = (item) => now.agents.filter((agent) => agent.shares.some((share) => share.item === item.id));

  function isHere(item) {
    const { street, agent, leaked } = now.place;
    if (street !== undefined) return streetOf(item) === street;
    if (agent) return agentsOf(item).some(({ id }) => id === agent);
    return leaked ? !!item.leaked : true;
  }

  // --- Classic ------------------------------------------------------------------------

  const isClassic = () => globalThis.homeVaultLook.isClassic();
  const library = globalThis.homeVaultLibrary({ now, manage, refresh, button, small, sure, agentsOf, streetOf, called, go, open: (id) => open(id), drag: DRAG, all: () => leave(), nextStyle: town.nextStyle });
  async function laidOut() {
    if (state !== "open") return;
    frame();
    // What somebody has begun to fill in stays.
    if (now.page !== "items") return;
    if (detail.querySelector("form")) return look();
    drawn = null;
    look();
    await show(now.chosen);
  }

  function look() {
    streets();
    rows();
  }

  // --- the menu of the streets -------------------------------------------------------

  /** What is asked for in the menu: a name for a new street, or for this one. */
  let naming = null;

  function streets() {
    const { place } = now;
    const at = (where) => async () => {
      now.place = where;
      naming = null;
      main.classList.remove("menu");
      search.value = now.query = "";
      now.chosen = null;
      look();
      await show(null);
    };
    const way = (words, count, on, press, glyph) => {
      const made = make("button", { type: "button", className: "way", onclick: press }, glyph ? icon(glyph) : null, make("b", { textContent: words }), count === null ? null : make("span", { textContent: count }));
      if (on) made.setAttribute("aria-current", "true");
      return made;
    };
    /** An item can be dropped on a street. */
    const takes = (made, street) => {
      made.addEventListener("dragover", (event) => {
        if (!event.dataTransfer.types.includes(DRAG)) return;
        event.preventDefault();
        made.classList.add("over");
      });
      made.addEventListener("dragleave", () => made.classList.remove("over"));
      made.addEventListener("drop", async (event) => {
        event.preventDefault();
        made.classList.remove("over");
        const id = event.dataTransfer.getData(DRAG);
        if (await manage({ call: "change", id, change: { what: "street", street } })) await refresh();
      });
      return made;
    };
    const count = (id) => `${now.items.filter((item) => streetOf(item) === id).length}`;
    const rename = (known, save) => {
      const name = make("input", { type: "text", value: known, required: true, maxLength: 40, ariaLabel: text("streetName"), placeholder: text("streetName"), autocomplete: "off" });
      const stop = () => {
        naming = null;
        streets();
      };
      const form = make("form", { className: "naming" }, name, make("button", { type: "submit", className: "link", textContent: text("save") }), button("link", text("cancel"), stop));
      form.addEventListener("submit", async (event) => {
        event.preventDefault();
        if (!(await save(name.value))) return;
        naming = null;
        await refresh();
      });
      queueMicrotask(() => name.focus());
      return form;
    };

    const all = [];
    for (const { id, name } of now.streets) {
      const on = place.street === id;
      if (on && naming === "this") {
        all.push(rename(name, (typed) => manage({ call: "rename_street", id, name: typed })));
        continue;
      }
      all.push(takes(way(name, count(id), on, at({ street: id })), id));
      if (!on) continue;
      const change = button("link", text("rename"), () => {
        naming = "this";
        streets();
      });
      const remove = sure("link danger", text("removeStreet"), async () => {
        if (await manage({ call: "remove_street", id })) await refresh();
      });
      remove.title = text("housesStay");
      all.push(make("div", { className: "row acts" }, change, remove));
    }
    if (now.streets.length && count(null) !== "0") all.push(takes(way(text("noStreet"), count(null), place.street === null, at({ street: null })), null));
    all.push(
      naming === "new"
        ? rename("", async (name) => {
            const style = await town.nextStyle(now.streets.map((street) => street.style));
            const made = await manage({ call: "add_street", name, style });
            if (made) now.place = { street: made.id };
            return made;
          })
        : way(text("addStreet"), null, false, () => {
            naming = "new";
            streets();
          }, "add"),
    );
    const leaked = now.items.filter((item) => item.leaked).length;
    if (leaked) all.push(way(text("leakedPasswords"), `${leaked}`, place.leaked, at({ leaked: true }), "warn"));
    if (now.twice.length) all.push(way(text("duplicates"), `${now.twice.length}`, false, () => go("twice"), "copy"));

    const guests = now.agents.map((agent) => way(called(agent.name), `${agent.shares.length}`, place.agent === agent.id, at({ agent: agent.id }), "agent"));
    const turn = button("link", text(isCabinet() ? "showTown" : "showCabinet"), () => {
      localStorage.cabinet = isCabinet() ? "no" : "yes";
      look();
    });
    menu.replaceChildren(
      make("div", { className: "head" }, make("h2", { textContent: text("streets") }), now.items.length ? turn : null),
      way(text("wholeTown"), `${now.items.length}`, !Object.keys(place).length, at({})),
      ...all,
      ...(guests.length ? [make("div", { className: "head" }, make("h2", { textContent: text("agents") }))] : []),
      ...guests,
      way(text(guests.length ? "manageAgents" : "connectAgent"), null, false, () => go("agents"), guests.length ? "settings" : "agent"),
    );
  }

  const isCabinet = () => (localStorage.cabinet ? localStorage.cabinet === "yes" : now.items.length > CROWDED);

  /** Without accents, so that "dien luc" finds "Điện lực". */
  const fold = (words) => words.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().replaceAll("đ", "d");

  function found() {
    const words = fold(now.query).split(/\s+/).filter(Boolean);
    // As they stand in the groups, for the arrow keys.
    const all = isClassic() ? library.sorted(now.items) : now.items;
    return all.filter((item) => {
      if (!words.length && !isHere(item)) return false;
      const all = fold([item.name, item.about, ...item.urls].join("\n"));
      return words.every((word) => all.includes(word));
    });
  }

  function rows() {
    if (!now.items.length) {
      stage.replaceChildren(empty("house", text("noItems"), text("noItemsHint"), button("wide main", text("addItem"), () => edit(null))));
      return;
    }
    const here = found();
    if (isClassic()) {
      if (library.element.parentNode !== stage) stage.replaceChildren(library.element);
      library.draw(here, !!now.query);
      return;
    }
    if (!here.length) return stage.replaceChildren(empty("close", text("noMatch")));
    if (!isCabinet()) {
      if (town.element.parentNode !== stage) stage.replaceChildren(town.element);
      const shown = new Set(here.map((item) => item.id));
      const { street } = now.place;
      const items = now.items.map((item) => {
        const [times, last] = now.uses[item.id] ?? [0, 0];
        return { ...item, times, last, logo: item.picture, agents: agentsOf(item).length, away: !shown.has(item.id) };
      });
      town.draw({ items, streets: now.streets, same: now.same, chosen: now.chosen, street: now.query ? undefined : street, seeks: !!now.query });
      return;
    }
    const drawers = here.map((item) => {
      const trouble = item.leaked ? text("leaked") : item.weak ? text("weak") : "";
      const words = make("div", {}, make("b", { textContent: item.name }), make("span", { className: trouble && "trouble", textContent: trouble || item.about }));
      const face = item.picture ? make("img", { className: "sign", src: item.picture, alt: "" }) : letter(item.name);
      const agents = agentsOf(item).length;
      const lantern = agents ? make("span", { className: "lantern", role: "img", label: text("agentsHere", `${agents}`) }, icon("agent")) : null;
      const row = make("button", { type: "button", className: "pick drawer", onclick: () => open(item.id) }, face, words, lantern);
      row.classList.toggle("ajar", !!trouble);
      row.dataset.item = item.id;
      if (item.id === now.chosen) row.setAttribute("aria-current", "true");
      return row;
    });
    const top = list.scrollTop;
    list.replaceChildren(...drawers);
    if (list.parentNode !== stage) stage.replaceChildren(list);
    list.scrollTop = top;
  }

  const LABELS = { code: "security" };
  const labelOf = (key) => text(LABELS[key] ?? key);

  /** Resolves once nobody presses anything there. What is drawn again under a
      press would take it away. */
  let pressed = null;
  detail.addEventListener("pointerdown", () => {
    let end;
    pressed = new Promise((resolve) => (end = resolve));
    // The click comes right after this.
    const up = () => setTimeout(() => {
      pressed = null;
      end();
    });
    for (const type of ["pointerup", "pointercancel"]) addEventListener(type, up, { once: true, capture: true });
  });

  /** The item that is on the page, or on its way there. */
  let drawn = null;

  /** What is already open is not drawn again: that would take the next press. */
  const open = (id) => (id === now.chosen && id === drawn ? undefined : show(id));

  async function show(id) {
    now.chosen = drawn = id;
    rows();
    const known = now.items.some((item) => item.id === id);
    main.classList.toggle("chosen", known);
    if (!known) return detail.replaceChildren();
    const mine = forms;
    const item = await manage({ call: "item", id });
    await pressed;
    if (!item) drawn = null;
    if (!item || now.chosen !== id || mine !== forms) return;
    // What is copied or looked at was used, which the town shows.
    const value = async (field) => (await manage({ call: "value", id, field, uses: true }))?.value;

    const fields = item.fields.map(({ key, secret, value: shown }) => {
      const row = copies(labelOf(key), () => value(key), secret, null, shown);
      row.classList.toggle("first", key === "password");
      return row;
    });
    const before = item.fields.filter(({ key }) => key === "username" || key === "password").length;
    if (item.code) fields.splice(before, 0, codeOf(item));
    for (const { url, rule } of item.addresses) {
      fields.push(copies(text("url"), () => url, false, make("span", { className: "quiet", textContent: text(`rule_${rule}`) }), url));
    }
    for (const site of item.passkeys) {
      fields.push(make("div", { className: "field" }, make("div", {}, make("span", { textContent: text("passkey") }), make("span", { className: "value", textContent: site }))));
    }

    const { picture } = now.items.find((one) => one.id === id);
    const same = now.same.find((ids) => ids.includes(id))?.filter((one) => one !== id) ?? [];
    const names = same.map((one) => now.items.find((known) => known.id === one)?.name).filter(Boolean);
    const troubles = [
      item.leaked && text("leakedHint", item.leaked.toLocaleString(document.documentElement.lang)),
      item.weak && text(isClassic() ? "weakPlain" : "weakHint"),
      names.length && text(isClassic() ? "samePassword" : "sameLock", names.join(", ")),
    ].filter(Boolean);
    const sharing = make("div");
    const share = () => sharing.replaceChildren(make("h2", { textContent: text("canUse") }), sharesOf(id));
    // What is not there yet is behind one button.
    const hidden = own.hidden(item);
    const place = make("div");
    const begin = (made) => {
      const box = made.classList.contains("group") ? made : make("div", { className: "group" }, made);
      box.dataset.new = "";
      place.replaceChildren(box);
      [...box.querySelectorAll("button")].at(-1).click();
    };
    const more = [
      [text("addHidden"), () => begin(hidden.add)],
      !item.codes.all && [text("recoveryCodes"), () => begin(own.codes(item))],
      !item.logo_link && !here && ["Logo", () => begin(own.logo(item, !!picture))],
      !item.code && item.login && [text("totpSetup"), () => edit(id, "totp")],
      !agentsOf(item).length && [text("letAgent"), () => (now.agents.length ? share() : go("agents"))],
    ].filter(Boolean);
    const adding = make("div", { className: "group more", hidden: true }, ...more.map(([words, open]) => button("way", words, () => {
      adding.hidden = true;
      open();
    })));
    const acts = [
      button("wide", text("edit"), () => edit(id)),
      sure("wide danger", text("delete"), async () => {
        if (!(await manage({ call: "delete", id }))) return;
        now.chosen = null;
        say(text("inTrash"));
        await items();
      }),
    ];
    const one = now.items.find((one) => one.id === id);
    const classic = isClassic();
    const face = classic ? library.face(one) : picture ? make("img", { className: "sign", src: picture, alt: "" }) : letter(item.name);
    if (classic) library.tint(detail, one);
    const group = now.streets.find((street) => street.id === streetOf(one))?.name;
    detail.replaceChildren(
      make(
        "div",
        { className: "top" },
        small("back", text("back"), () => show(null)),
        face,
        classic ? make("div", {}, make("h1", { textContent: item.name }), make("p", { textContent: group ?? "" })) : make("h1", { textContent: item.name }),
        ...(classic ? [] : acts),
      ),
      troubles.length ? make("div", { className: "troubles" }, ...troubles.map((why) => make("p", { className: "trouble", textContent: why }))) : "",
      make("div", { className: "group" }, ...fields),
      own.old(item) ?? "",
      item.codes.all ? own.codes(item) : "",
      make("div", { className: "group" }, ...hidden.rows, item.logo_link ? own.logo(item, !!picture) : "", own.street(item, now.streets)),
      sharing,
      place,
      make("div", { className: classic ? "end" : "" }, ...(classic ? acts : []), button("wide", text("add"), () => (adding.hidden = !adding.hidden))),
      adding,
    );
    if (agentsOf(item).length) share();
  }

  /** Classic shows the drawing, the materials show the word. */
  function faced(press, glyph, words) {
    press.classList.add("faced");
    press.title = words;
    press.replaceChildren(icon(glyph), make("span", { textContent: words }));
  }

  /** A field of the item. The whole row copies. `value` gets what is behind
      it, and a secret is only shown when it is asked for. */
  function copies(label, value, secret, extra, shown = "") {
    const HIDDEN = "••••••••••";
    const words = shown instanceof Node ? shown : make("span", { className: "value", textContent: secret ? HIDDEN : shown });
    let open = false;
    const eye = secret
      ? button("link quiet", text("reveal"), async () => {
          const real = open ? HIDDEN : await value();
          if (real === undefined) return;
          open = !open;
          words.textContent = real;
          faced(eye, open ? "eye-off" : "eye", text(open ? "hide" : "reveal"));
        })
      : null;
    if (eye) faced(eye, "eye", text("reveal"));
    const take = button("link", text("copy"), async () => {
      const real = await value();
      if (real === undefined) return;
      await copy(real);
      flash(row);
    });
    faced(take, "copy", text("copy"));
    take.setAttribute("aria-label", `${text("copy")} ${label}`);
    take.classList.add("take");
    const row = make("div", { className: "field copies" }, make("div", {}, make("span", { textContent: label }), words, make("span", { className: "copied", ariaHidden: "true", textContent: text("wasCopied") })), eye, extra, take);
    row.addEventListener("click", (event) => {
      if (!event.target.closest("button") && getSelection().isCollapsed) take.click();
    });
    return row;
  }

  function codeOf(item) {
    const words = make("span", { className: "value code-now" });
    const left = make("span", { className: "quiet" });
    const parts = Array.from({ length: 15 }, () => make("i"));
    const count = make("div", { className: "count", ariaHidden: "true" }, ...parts);
    const tell = ({ value, seconds, period }) => {
      const part = seconds / period;
      count.style.setProperty("--left", part);
      count.classList.toggle("soon", seconds <= 5);
      parts.forEach((one, at) => one.style.setProperty("--lit", Math.min(1, Math.max(0, part * 15 - at))));
      words.textContent = value.replace(/^(\d{3})(\d+)$/, "$1 $2");
      left.textContent = `${seconds} s`;
    };
    let { code } = item;
    tell(code);
    const timer = setInterval(async () => {
      if (!words.isConnected) return clearInterval(timer);
      code = { ...code, seconds: code.seconds - 1 };
      if (code.seconds > 0) return tell(code);
      code.seconds = code.period;
      const next = await ask({ type: "manage", ask: { call: "item", id: item.id } });
      if (next.code) tell((code = next.code));
    }, 1000);
    const row = copies(text("totp"), async () => (await manage({ call: "value", id: item.id, field: "totp", uses: true }))?.value, false, null, words);
    row.firstChild.append(make("div", { className: "time" }, count, left));
    row.classList.add("code-row");
    return row;
  }

  function sharesOf(id) {
    const rows = now.agents.map((agent) => {
      const given = agent.shares.find((share) => share.item === id);
      const how = make("select", { ariaLabel: agent.name });
      for (const [value, words] of [["no", "shareNo"], ["ask", "shareAsk"], ["auto", "shareAuto"]]) {
        how.append(make("option", { value, textContent: text(words), selected: value === (given?.how ?? "no") }));
      }
      const browser = make("input", { type: "checkbox", checked: !!given?.browser, disabled: !given });
      const change = async () => {
        how.disabled = browser.disabled = true;
        const call = { call: "share", item: id, agent: agent.id, how: how.value, browser: how.value !== "no" && browser.checked };
        await manage(call);
        if (now.chosen === id) await refresh();
      };
      how.addEventListener("change", change);
      browser.addEventListener("change", change);
      return make(
        "div",
        { className: "field shares" },
        make("div", {}, make("span", { className: "value", textContent: called(agent.name) })),
        make("label", { className: "check" }, browser, text("shareBrowser")),
        how,
      );
    });
    return make("div", { className: "group" }, ...rows);
  }

  async function edit(id, first = "name") {
    const draft = id ? await manage({ call: "draft", id }) : { id: "", login: true };
    const { street } = now.place;
    if (!draft) return;
    now.chosen = id;
    main.classList.add("chosen");
    const inputs = {};
    const field = (name, label, properties = {}, extra = null) => {
      const { tag = "input", ...rest } = properties;
      inputs[name] = make(tag, { ...(tag === "input" && { type: "text" }), value: draft[name] ?? "", spellcheck: false, autocomplete: "off", ...rest });
      return make("label", { className: "field" }, text(label), extra ? make("div", { className: "with" }, inputs[name], extra) : inputs[name]);
    };
    const strong = small("generate", text("generate"), async (event) => {
      event.preventDefault();
      await generate();
    });
    // For websites that do not take every password. A change makes a new one.
    const LENGTHS = [6, 8, 10, 12, 14, 16, 18, 20, 24, 28, 32, 40, 48, 64];
    const how = { length: 20, upper: true, digits: true, symbols: true, ...(await ask({ type: "settings" })).making };
    // Its buttons stay, so that quick presses all count.
    const lengthAt = (by) => LENGTHS[LENGTHS.indexOf(how.length) + by];
    const longer = (by) => {
      const made = button("link", by > 0 ? "+" : "−", () => {
        how.length = lengthAt(by) ?? how.length;
        generate();
      });
      made.setAttribute("aria-label", text(by > 0 ? "longer" : "shorter"));
      return made;
    };
    const part = (key, words, label) => {
      const made = button("link part", words, () => {
        how[key] = !how[key];
        generate();
      });
      made.setAttribute("aria-label", text(label));
      return [key, made];
    };
    const [less, more, size] = [longer(-1), longer(1), make("b")];
    const easy = button("link part", text("easy"), () => {
      how.easy = !how.easy;
      // Syllables hold less in the same length, so it grows with them.
      if (how.easy) how.length = Math.max(how.length, 24);
      generate();
    });
    easy.setAttribute("aria-label", text("easyLabel"));
    const parts = [["easy", easy], part("upper", "ABC", "capitals"), part("digits", "123", "digits"), part("symbols", "#$&", "symbols")];
    const recipe = make("div", { className: "recipe", hidden: true }, less, size, more, ...parts.slice(1).map(([, made]) => made), easy);
    function tellRecipe() {
      size.textContent = how.length;
      less.disabled = !lengthAt(-1);
      more.disabled = !lengthAt(1);
      for (const [key, made] of parts) made.setAttribute("aria-pressed", !!how[key]);
    }
    async function generate() {
      const made = await manage({ call: "generate", options: how });
      if (!made) return;
      inputs.password.value = made.password;
      inputs.password.type = "text";
      // Also for the ones that are made on a website.
      ask({ type: "change", wanted: { making: { ...how } } });
      tellRecipe();
      recipe.hidden = false;
    }
    const addresses = make("div", { className: "fields addresses" });
    const address = ({ url, rule } = { url: "", rule: "site" }) => {
      const input = make("input", { type: "text", value: url, inputMode: "url", ariaLabel: text("url"), spellcheck: false, autocomplete: "off" });
      const which = make("select", { ariaLabel: text("rule") });
      for (const one of ["site", "host", "path", "exact", "never"]) {
        which.append(make("option", { value: one, textContent: text(`rule_${one}`), selected: one === rule }));
      }
      addresses.append(make("div", { className: "with" }, input, which));
      return input;
    };
    for (const one of draft.addresses?.length ? draft.addresses : [undefined]) address(one);
    const login = make(
      "div",
      { className: "fields", hidden: !draft.login },
      field("username", "username"),
      field("password", "password", {}, strong),
      recipe,
      field("totp", "totpSetup"),
    );
    const cardInputs = {};
    const ofCard = (name, label, properties = {}) => {
      cardInputs[name] = make("input", { type: "text", value: draft.card?.[name] ?? "", spellcheck: false, autocomplete: "off", ...properties });
      return make("label", { className: "field" }, text(label), cardInputs[name]);
    };
    const card = make(
      "div",
      { className: "fields", hidden: !draft.card },
      ofCard("number", "number", { inputMode: "numeric" }),
      ofCard("holder", "holder"),
      make("div", { className: "with" }, ofCard("expiry_month", "expiry_month", { placeholder: "MM" }), ofCard("expiry_year", "expiry_year", { placeholder: "YYYY" }), ofCard("code", "security")),
    );
    const kind = make("select", { ariaLabel: text("kind") });
    for (const [value, words] of [["login", "kindLogin"], ["card", "kindCard"], ["note", "kindNote"]]) kind.append(make("option", { value, textContent: text(words) }));
    kind.addEventListener("change", () => {
      draft.login = kind.value === "login";
      draft.card = kind.value === "card" ? {} : null;
      login.hidden = !draft.login;
      card.hidden = !draft.card;
    });
    const save = make("button", { type: "submit", className: "wide main", textContent: text("save") });
    const form = make(
      "form",
      { className: "fields" },
      make("div", { className: "top" }, make("h1", { textContent: text(id ? "edit" : "addItem") }), id ? null : kind),
      field("name", "itemName", { required: true }),
      login,
      card,
      make("div", { className: "field" }, text("url"), addresses, make("div", {}, button("link", text("addAddress"), () => address().focus()))),
      field("notes", "notes", { tag: "textarea" }),
      make("div", { className: "end" }, button("wide", text("cancel"), () => show(id)), save),
    );
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      save.disabled = true;
      const values = Object.fromEntries(Object.entries(inputs).map(([name, input]) => [name, input.value]));
      const rows = [...addresses.children].map(({ children: [url, rule] }) => ({ url: url.value, rule: rule.value }));
      const typed = draft.card && Object.fromEntries(Object.entries(cardInputs).map(([name, input]) => [name, input.value.trim()]));
      const done = await manage({ call: "save", draft: { ...draft, ...values, card: typed, addresses: rows } });
      save.disabled = false;
      if (!done) return;
      // A new house stands on the street that is looked at.
      if (!id && street) await manage({ call: "change", id: done.id, change: { what: "street", street } });
      now.chosen = done.id;
      now.query = search.value = "";
      say(text("saved"));
      await items();
    });
    forms++;
    drawn = null;
    detail.replaceChildren(form);
    inputs[first].focus();
  }

  const own = globalThis.homeVaultOwn({ manage, say, copy, button, copies, refresh });
  const twice = globalThis.homeVaultTwice({ main, manage, say, button, small, called, labelOf, back: () => go("items") });

  const door = globalThis.homeVaultAsks({ tell, manage, say, button, called, step });

  // --- agents ----------------------------------------------------------------------

  async function agents() {
    const found = await manage({ call: "agents" });
    if (!found || now.page !== "agents") return;
    now.agents = found.agents;
    const name = make("input", { type: "text", required: true, placeholder: text("agentName"), ariaLabel: text("agentName"), autocomplete: "off" });
    const add = make("form", { className: "top" }, name, make("button", { type: "submit", className: "wide main", textContent: text("addAgent") }));
    add.addEventListener("submit", async (event) => {
      event.preventDefault();
      const made = await manage({ call: "add_agent", name: name.value });
      if (made) code(name.value.trim(), made.code);
    });
    const rows = now.agents.map((agent) =>
      make(
        "div",
        { className: "field" },
        icon("agent"),
        make("div", {}, make("span", { className: "value", textContent: called(agent.name) }), button("link", text("agentItems", `${agent.shares.length}`), () => {
          now.place = { agent: agent.id };
          go("items");
        })),
        sure("wide", text("moveAgent"), async () => {
          const made = await manage({ call: "move_agent", id: agent.id });
          if (made) code(called(agent.name), made.code);
        }),
        sure("wide danger", text("delete"), async () => {
          if (await manage({ call: "remove_agent", id: agent.id })) await agents();
        }),
      ),
    );
    main.className = "single";
    main.replaceChildren(
      make("h1", { textContent: text("agents") }),
      make("p", { textContent: text("noAgentsHint") }),
      make("p", {}, `${text("agentSteps")} `, make("a", { href: text("agentGuideLink"), target: "_blank", rel: "noreferrer", textContent: text("agentGuide") })),
      add,
      rows.length ? make("div", { className: "group" }, ...rows) : empty("agent", text("noAgents")),
    );
  }

  function code(name, value) {
    const command = `hv agent join --server ${now.account.server}`;
    const guide = make("a", { href: text("agentGuideLink"), target: "_blank", rel: "noreferrer", textContent: text("agentGuide") });
    const letter = text("agentLetter", name, now.account.server, text("agentGuideLink"), command, value);
    const line = (words) => make("div", { className: "field" }, make("div", {}, make("code", { className: "value", textContent: words })), small("copy", text("copy"), () => copy(words)));
    main.className = "single";
    main.replaceChildren(
      make("h1", { textContent: text("agentCode", name) }),
      make("p", { textContent: text("agentLetterHint") }),
      make("div", { className: "group told" }, make("p", { textContent: letter }), button("wide main", text("copyLetter"), () => copy(letter))),
      make("p", { textContent: text("agentCodeHint") }),
      make("div", { className: "group" }, line(command), line(value)),
      make("p", { textContent: text("agentNext") }),
      make("div", { className: "end" }, guide, button("wide", text("doneButton"), () => go("agents"))),
    );
  }

  // --- the account --------------------------------------------------------------------

  async function account() {
    const [found, steps] = [await manage({ call: "mail" }), await tell({ type: "second" })];
    const [settings, known] = [await tell({ type: "settings" }), await tell({ type: "devices" })];
    const [phones, trash] = [await manage({ call: "phones" }), await manage({ call: "trash" })];
    if (!found || !steps || !settings || !known || !phones || !trash || now.page !== "account") return;
    const { second, site } = steps;
    const row = (title, hint, ...buttons) =>
      make("div", { className: "field" }, make("div", {}, make("span", { className: "value", textContent: title }), make("span", { textContent: hint })), ...buttons);
    const press = (key, label, work) => make("button", { type: "button", className: "wide", textContent: text(key), label, onclick: work });
    // It moves only when what it stands for has changed.
    const turn = (on, title, work) => {
      const made = make("button", { type: "button", className: "switch", role: "switch", label: title, onclick: work }, make("i"));
      made.setAttribute("aria-checked", !!on);
      return made;
    };
    const off = (title, change) => () => confirm({ title, hint: text("confirmHint"), action: text("turnOff"), change: () => change });

    const mail = row(text("mail"), found.email ?? text(found.on ? "mailHint" : "noMail"), found.on ? press(found.email ? "change" : "add", null, () => setMail(found.email)) : null);
    const totp = row(
      text("authenticator"),
      text(second.totp ? "isOn" : "totpHint"),
      turn(second.totp, text("authenticator"), second.totp ? off(text("authenticator"), { do: "remove_totp" }) : addTotp),
    );
    const canMail = second.mail || (found.on && found.email);
    const byMail = row(
      text("mailWay"),
      text(second.mail ? "isOn" : canMail ? "mailWayHint" : "mailFirst"),
      canMail
        ? turn(second.mail, text("mailWay"), second.mail
            ? off(text("mailWay"), { do: "set_mail", on: false })
            : () => confirm({ title: text("mailWay"), hint: text("mailTo", found.email), action: text("turnOn"), change: () => ({ do: "set_mail", on: true }) }))
        : null,
    );
    const passkey = row("Passkey", text(site ? "passkeyHint" : "passkeyNeeds"), site ? press("addPasskey", null, () => addPasskey(steps)) : null);
    const keys = second.passkeys.map(({ id, name, vault_key: opens }) =>
      row(name, text(opens ? "passkeyOpens" : "passkeyAfter"), press("delete", `${text("delete")} ${name}`, () =>
        confirm({ title: `${text("delete")} ${name}`, hint: text("confirmHint"), action: text("delete"), change: () => ({ do: "remove_passkey", id }) }))),
    );
    const isOn = second.totp || second.mail || keys.length > 0;
    const backup = isOn
      ? row(text("backupCodes"), text("backupLeft", `${second.backup_left}`), press("newCodes", null, () =>
          confirm({ title: text("backupCodes"), hint: text("oldCodesStop"), action: text("newCodes"), change: () => ({ do: "new_backup_codes" }) })))
      : null;
    const master = row(text("master"), text("masterHint"), press("changePassword", null, changePassword));
    const leaks = row(text("findLeaks"), text("leaksHint"), turn(settings.checkLeaks, text("findLeaks"), () => setLeaks(!settings.checkLeaks)));
    const stay = row(text("stay"), text("stayHint"), turn(settings.stay, text("stay"), async () => {
      if (await tell({ type: "change", wanted: { stay: !settings.stay } })) await account();
    }));
    const devices = known.devices.map(({ id, name, last_seen, current }) => {
      const out = sure("wide", text("logout"), async () => {
        if (await tell({ type: "log-out-device", id })) await account();
      });
      out.setAttribute("aria-label", `${text("logout")} ${name}`);
      return row(name, current ? text("thisDevice") : ago(last_seen), current ? sure("wide", text("logout"), logOut) : out);
    });
    const paired = phones.phones.map(({ id, name, last_seen }) => {
      const out = sure("wide danger", text("delete"), async () => {
        if (await manage({ call: "remove_phone", id })) await account();
      });
      out.setAttribute("aria-label", `${text("delete")} ${name}`);
      return row(name, ago(last_seen), out);
    });
    const pair = row(text("pairPhone"), text(phones.work ? "pairPhoneHint" : "phoneNeeds"), phones.work
      ? press("add", text("pairPhone"), () => door.pair(qrCode, async (name) => {
          await go("account");
          if (name) say(text("phonePaired", name));
        }))
      : null);
    const deleted = trash.items.map(({ id, name, at }) => {
      const days = Math.ceil((at + trash.keeps - Date.now() / 1000) / 86400);
      const act = (made) => {
        made.setAttribute("aria-label", `${made.textContent} ${name}`);
        return made;
      };
      const done = async (call, words) => {
        if (!(await manage({ call, id })) || !(await load())) return;
        await account();
        if (words) say(text(words));
      };
      return row(name, text("daysLeft", `${days}`), act(button("wide", text("putBack"), () => done("restore", "isBack"))), act(sure("wide danger", text("forGood"), () => done("delete_for_good"))));
    });
    main.className = "single";
    main.replaceChildren(
      make("div", { className: "head" }, make("h1", { textContent: text("accountPage") }), appearance()),
      make(
        "div",
        { className: "sheets" },
        sheet("accountPage", "user", now.account.name, row(now.account.name, now.account.server), mail),
        sheet("securitySheet", "lock", text(settings.stay ? "staysOpen" : settings.checkLeaks ? "looksForLeaks" : ""), master, here ? "" : stay, leaks),
        sheet("devices", "screen", `${devices.length}`, ...devices),
        sheet("phones", "phone", paired.length ? `${paired.length}` : "", ...paired, pair),
        sheet("twoStep", "shield", text(isOn ? "isOn" : "isOff"), make("p", { textContent: text(here && !localStorage.remember ? "twoStepWeb" : "twoStepHint") }), ...[totp, passkey, ...keys, byMail, backup].filter(Boolean)),
        sheet(
          "exchange",
          "backup",
          "CSV, JSON",
          row(text("importTitle"), text("importHint"), press("chooseFile", null, importFile)),
          row(text("exportTitle"), text("exportHint"), press("exportTo", null, exportFile)),
        ),
        deleted.length ? sheet("trash", "delete", `${deleted.length}`, ...deleted) : "",
      ),
    );
  }

  /** When a device was seen, in the person's language. */
  function ago(seconds) {
    const words = new Intl.RelativeTimeFormat(document.documentElement.lang, { numeric: "auto" });
    const past = Math.max(0, Date.now() / 1000 - seconds);
    const [size, unit] = [[86400, "day"], [3600, "hour"], [60, "minute"]].find(([size]) => past >= size) ?? [1, "second"];
    return words.format(-Math.floor(past / size), unit);
  }

  async function setLeaks(on) {
    if (on) say(text("looking"));
    const done = await tell({ type: "check-leaks", on });
    if (!done) return;
    if (!(await load())) return;
    if (now.page === "account") await account();
    const found = now.items.filter((item) => item.leaked).length;
    if (!on) say(text("saved"));
    else if (done.left) say(text("leaksLater"), true);
    else say(found ? text("leaksFound", `${found}`) : text("noLeaks"), found > 0);
  }

  function changePassword() {
    const [first, old] = field(text("nowMaster"), { type: "password", autocomplete: "current-password" });
    const [second, password] = field(text("newMaster"), { type: "password", autocomplete: "new-password", minLength: 12 });
    const [third, again] = field(text("repeat"), { type: "password", autocomplete: "new-password" });
    step({
      title: text("changeMaster"),
      hint: text("changeMasterHint"),
      action: text("changePassword"),
      parts: [first, second, third],
      submit: async () => {
        if (password.value !== again.value) return say(text("notSame"), true);
        if (password.value.length < 12) return say(text("tooShort"), true);
        if (!(await tell({ type: "change-password", old: old.value, password: password.value }))) return;
        await go("account");
        say(text("saved"));
      },
    });
  }

  /** One lies open at a time. The edge of a closed one says how things stand. */
  function sheet(name, glyph, state, ...parts) {
    const made = make(
      "details",
      { className: "sheet", name: "account", open: now.sheet === name },
      make("summary", {}, icon(glyph), make("b", { textContent: text(name) }), make("span", { textContent: state })),
      ...parts,
    );
    made.addEventListener("toggle", () => {
      if (made.open) now.sheet = name;
    });
    return made;
  }

  // --- other apps -----------------------------------------------------------------------

  function importFile() {
    const pick = make("input", { type: "file", accept: ".csv,.json,.txt" });
    pick.addEventListener("change", async () => {
      const [chosen] = pick.files;
      if (!chosen) return;
      const file = await chosen.text();
      const found = await manage({ call: "look", file });
      if (!found) return;
      const left = [
        found.known && text("importKnown", `${found.known}`),
        found.passkeys && text("importPasskeys", `${found.passkeys}`),
      ].filter(Boolean);
      step({
        title: found.new ? text("importAsk", `${found.new}`) : text("importNothing"),
        hint: [chosen.name, ...left].join(". "),
        action: found.new ? text("importDo") : text("doneButton"),
        parts: [],
        submit: async () => {
          for (let rest = found.new; rest > 0; ) {
            const done = await manage({ call: "bring", file });
            // Whatever the reason, going on would not end.
            if (!done || done.left >= rest) return;
            rest = done.left;
            say(`${found.new - rest} / ${found.new}`);
          }
          await go("items");
          if (found.new) say(text("importDone", `${found.new}`));
        },
      });
    });
    pick.click();
  }

  function exportFile() {
    const [row, password] = field(text("master"), { type: "password", autocomplete: "current-password" });
    const kind = make("select", { ariaLabel: text("fileKind") });
    kind.append(make("option", { value: "json", textContent: text("kindJson") }), make("option", { value: "csv", textContent: text("kindCsv") }));
    step({
      title: text("exportTitle"),
      hint: text("exportWarning"),
      action: text("exportTo"),
      parts: [make("label", { className: "field" }, text("fileKind"), kind), row],
      submit: async () => {
        const table = kind.value === "csv";
        const made = await tell({ type: "export", password: password.value, table });
        if (!made) return;
        const url = URL.createObjectURL(new Blob([made.file], { type: table ? "text/csv" : "application/json" }));
        make("a", { href: url, download: `Home Vault.${kind.value}` }).click();
        setTimeout(() => URL.revokeObjectURL(url), 60000);
        await go("account");
        say(text("exportDone"));
      },
    });
  }

  const field = (label, properties) => {
    const input = make("input", { type: "text", required: true, spellcheck: false, autocomplete: "off", ...properties });
    return [make("label", { className: "field" }, label, input), input];
  };

  /** A page with one form, or only something to look at. It goes back to the
      account when it is done. */
  function step({ title, hint, parts, action, submit }) {
    const go_ = make("button", { type: "submit", className: "wide main", textContent: action });
    const made = make("form", { className: "fields" }, ...parts, make("div", { className: "end" }, button("wide", text("cancel"), () => go("account")), action ? go_ : null));
    made.addEventListener("submit", async (event) => {
      event.preventDefault();
      if (go_.disabled) return;
      go_.disabled = true;
      say("");
      await submit();
      go_.disabled = false;
    });
    main.replaceChildren(make("h1", { textContent: title }), make("p", { textContent: hint }), made);
    made.querySelector("input")?.focus();
  }

  /** Changing two-step login takes the master password. */
  function confirm({ title, hint, action, change, parts = [], send = "change-second" }) {
    const [row, password] = field(text("master"), { type: "password", autocomplete: "current-password" });
    step({
      title,
      hint,
      action,
      parts: [...parts, row],
      submit: async () => {
        const wanted = await change();
        if (!wanted) return;
        const done = await tell({ type: send, password: password.value, ...(send === "change-second" ? { change: wanted } : wanted) });
        if (!done) return;
        if (done.codes.length) return backupCodes(done.codes);
        await go("account");
        say(text("saved"));
      },
    });
  }

  function qrCode(rows) {
    const side = rows.length + 8;
    const picture = make("canvas", { width: side, height: side, className: "qr", role: "img", label: text("qrCode") });
    const pen = picture.getContext("2d");
    pen.fillStyle = "#fff";
    pen.fillRect(0, 0, side, side);
    pen.fillStyle = "#000";
    rows.forEach((row, y) => row.forEach((dark, x) => dark && pen.fillRect(x + 4, y + 4, 1, 1)));
    return picture;
  }

  async function addTotp() {
    const setup = await tell({ type: "new-totp" });
    if (!setup) return;
    const picture = qrCode(setup.qr);
    const [row, code] = field(text("sixDigits"), { inputMode: "numeric", autocomplete: "one-time-code" });
    const secret = make("code", { className: "secret", ariaHidden: "true", textContent: setup.secret.match(/.{1,4}/g).join(" ") });
    confirm({
      title: text("authenticator"),
      hint: text("totpSteps"),
      action: text("turnOn"),
      parts: [picture, secret, row],
      change: () => ({ do: "set_totp", secret: setup.secret, code: code.value }),
    });
  }

  function addPasskey({ second, site, user, name }) {
    const [row, called] = field(text("passkeyName"), { placeholder: "YubiKey" });
    confirm({
      title: text("addPasskey"),
      hint: text("passkeyHint"),
      action: text("addPasskey"),
      parts: [row],
      send: "add-passkey",
      change: async () => {
        try {
          const { made, secret } = await passkeys.make({ site, user, name, known: second.passkeys });
          return { made: { name: called.value, ...made }, secret };
        } catch {
          say(text("noPasskey"), true);
        }
      },
    });
  }

  function backupCodes(codes) {
    main.replaceChildren(
      make("h1", { textContent: text("backupCodes") }),
      make("p", { textContent: text("backupHint") }),
      make("output", { className: "code codes", ariaHidden: "true", textContent: codes.join("\n") }),
      make("div", { className: "end" }, button("wide", text("copy"), () => copy(codes.join("\n"))), button("wide main", text("stored"), () => go("account"))),
    );
  }

  function setMail(known) {
    const [row, email] = field(text("mail"), { type: "email", value: known ?? "", autocomplete: "email" });
    step({
      title: text("mail"),
      hint: text("mailHint"),
      action: text("sendCode"),
      parts: [row],
      submit: async () => {
        if (await manage({ call: "set_mail", email: email.value })) mailCode(email.value);
      },
    });
  }

  /** The address counts once the code sent there comes back. */
  function mailCode(email) {
    const [row, code] = field(text("mailedCode"), { autocomplete: "one-time-code" });
    step({
      title: text("mail"),
      hint: text("mailSent", email),
      action: text("confirm"),
      parts: [row],
      submit: async () => {
        if (!(await manage({ call: "confirm_mail", code: code.value }))) return;
        await go("account");
        say(text("saved"));
      },
    });
  }

  // --- start ------------------------------------------------------------------------

  async function logOut() {
    await ask({ type: "logout" });
    start();
  }

  let state = "";
  let starts = 0;
  async function start() {
    const mine = ++starts;
    const found = await ask({ type: "status" });
    if (mine !== starts || stopped) return;
    state = found.state;
    // Several things notice that it locked. What is typed by then stays.
    if (state === "locked" && view.querySelector(".unlock")) return;
    const alone = (...parts) => {
      document.body.classList.add("alone");
      view.replaceChildren(...parts);
    };
    if (state !== "open") {
      // Nothing of the vault stays on the page.
      Object.assign(now, { page: "items", place: {}, chosen: null, items: [], streets: [], same: [], twice: [], agents: [], uses: {}, query: "" });
      town.clear();
      library.clear();
      door.clear();
      menu.replaceChildren();
      search.value = "";
      list.replaceChildren();
      detail.replaceChildren();
      main.replaceChildren();
      view.replaceChildren();
    }
    if (state === "unpaired") return dispatchEvent(new Event("home-vault-setup", { cancelable: true })) && location.replace("setup.html");
    if (found.by === "app") return alone(empty("house", text("useApp"), text("useAppHint"), button("wide", text("open"), () => ask({ type: "show" }))));
    if (state === "locked") {
      const form = globalThis.homeVaultUnlock(start, { passkey: true });
      alone(make("div", { className: "unlock" }, logo(), make("h1", { textContent: text("locked") }), form, make("footer", {}, button("link", text("logout"), logOut))));
      corner();
      return form.querySelector("input").focus();
    }
    if (state !== "open") return alone(empty("close", "Home Vault", trouble(found), button("wide", text("back"), start)));
    document.body.classList.remove("alone");
    now.account = await ask({ type: "account" });
    view.replaceChildren(nav, door.place, main, status);
    door.look();
    await go(now.page);
    if (now.page === "items" && !onPhone) search.focus();
  }

  // It can lock while the page is open.
  const looking = setInterval(async () => {
    if (state !== "open") return;
    const found = await ask({ type: "status" });
    if (stopped) return;
    if (found.state !== "open") start();
    else if (!document.hidden) door.look();
  }, 5000);
  addEventListener("home-vault-open", start);
  addEventListener("home-vault-layout", laidOut);
  // Another one of these takes over, in another language.
  let stopped = false;
  addEventListener("home-vault-stop", () => {
    stopped = true;
    clearInterval(looking);
    removeEventListener("home-vault-open", start);
    removeEventListener("home-vault-layout", laidOut);
    globalThis.homeVaultPlace = state === "open" ? { page: now.page, sheet: now.sheet } : {};
    door.clear();
    view.replaceChildren();
  }, { once: true });
  start();
})();
