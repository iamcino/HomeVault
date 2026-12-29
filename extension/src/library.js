// The vault in the Classic look: the items in groups, as in the app. There is no
// town, so a street is a group.

globalThis.homeVaultLibrary = ({ now, manage, refresh, button, small, sure, agentsOf, streetOf, called, go, open, drag, all, nextStyle }) => {
  const { text, make } = globalThis.homeVault;

  // What an item is about, by the names in crates/client/src/sort.rs. The same
  // drawings as in crates/app/ui/classic.slint, on a square of 20.
  const PICTURES = {
    card: "M4 4h12a2 2 0 0 1 2 2v.8H2V6a2 2 0 0 1 2-2ZM2 9h16v5a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2Zm2.5 3v1.5h4V12Z",
    note: "M10 2v4.5c0 .83.67 1.5 1.5 1.5H16v8.5c0 .83-.67 1.5-1.5 1.5h-9A1.5 1.5 0 0 1 4 16.5v-13C4 2.67 4.67 2 5.5 2zm1 .25V6.5c0 .28.22.5.5.5h4.25z",
    mail: "M18 7.37v7.13a2.5 2.5 0 0 1-2.5 2.5h-11A2.5 2.5 0 0 1 2 14.5V7.37l7.75 4.56c.15.1.35.1.5 0zM15.5 4a2.5 2.5 0 0 1 2.48 2.22L10 10.92l-7.98-4.7A2.5 2.5 0 0 1 4.5 4z",
    calendar: "M5.5 3A2.5 2.5 0 0 0 3 5.5V6h14v-.5A2.5 2.5 0 0 0 14.5 3zM17 7H3v7.5A2.5 2.5 0 0 0 5.5 17h9a2.5 2.5 0 0 0 2.5-2.5zm-9 3a1 1 0 1 1-2 0 1 1 0 0 1 2 0m-1 4a1 1 0 1 1 0-2 1 1 0 0 1 0 2m4-4a1 1 0 1 1-2 0 1 1 0 0 1 2 0m-1 4a1 1 0 1 1 0-2 1 1 0 0 1 0 2m4-4a1 1 0 1 1-2 0 1 1 0 0 1 2 0",
    code: "M1.90 9.57L1.81 9.85L1.81 10.15L1.90 10.43L2.07 10.68L5.77 14.68L6.01 14.87L6.31 14.98L6.62 14.99L6.92 14.91L7.18 14.73L7.37 14.49L7.48 14.19L7.49 13.88L7.41 13.58L7.23 13.32L4.16 10.00L7.23 6.68L7.41 6.42L7.49 6.12L7.48 5.81L7.37 5.51L7.18 5.27L6.92 5.09L6.62 5.01L6.31 5.02L6.01 5.13L5.77 5.32L2.07 9.32ZM7.78 15.89L7.94 16.15L8.18 16.35L8.47 16.47L8.78 16.50L9.09 16.42L9.35 16.26L9.55 16.02L9.67 15.73L12.27 4.73L12.30 4.42L12.22 4.11L12.06 3.85L11.82 3.65L11.53 3.53L11.22 3.50L10.91 3.58L10.65 3.74L10.45 3.98L10.33 4.27L7.73 15.27L7.70 15.58ZM12.59 13.58L12.51 13.88L12.52 14.19L12.63 14.49L12.82 14.73L13.08 14.91L13.38 14.99L13.69 14.98L13.99 14.87L14.23 14.68L17.93 10.68L18.10 10.43L18.19 10.15L18.19 9.85L18.10 9.57L17.93 9.32L14.23 5.32L13.99 5.13L13.69 5.02L13.38 5.01L13.08 5.09L12.82 5.27L12.63 5.51L12.52 5.81L12.51 6.12L12.59 6.42L12.77 6.68L15.84 10.00L12.77 13.32Z",
    server: "M4.5 3h11A1.5 1.5 0 0 1 17 4.5v3A1.5 1.5 0 0 1 15.5 9h-11A1.5 1.5 0 0 1 3 7.5v-3A1.5 1.5 0 0 1 4.5 3ZM6 5v2h2V5ZM4.5 11h11a1.5 1.5 0 0 1 1.5 1.5v3a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 3 15.5v-3A1.5 1.5 0 0 1 4.5 11ZM6 13v2h2v-2Z",
    wifi: "M5.12 7.49L6.03 7.02L6.98 6.64L7.97 6.36L8.98 6.20L10.00 6.14L11.02 6.20L12.03 6.36L13.02 6.64L13.97 7.02L14.88 7.49L15.73 8.07L16.55 8.76L16.82 8.93L17.13 9.00L17.44 8.97L17.73 8.85L17.96 8.65L18.13 8.38L18.20 8.07L18.17 7.76L18.05 7.47L17.85 7.24L16.89 6.44L15.96 5.81L14.86 5.22L13.71 4.76L12.52 4.42L11.29 4.22L10.05 4.14L8.81 4.21L7.59 4.40L6.39 4.72L5.14 5.22L4.14 5.75L3.11 6.44L2.15 7.24L1.95 7.47L1.83 7.76L1.80 8.07L1.87 8.38L2.04 8.65L2.27 8.85L2.56 8.97L2.87 9.00L3.18 8.93L3.45 8.76L4.27 8.07ZM7.73 10.95L8.28 10.73L8.84 10.58L9.42 10.48L10.00 10.45L10.58 10.48L11.16 10.58L11.72 10.73L12.27 10.95L12.78 11.22L13.27 11.55L13.75 11.96L14.02 12.13L14.32 12.20L14.64 12.17L14.93 12.05L15.16 11.85L15.33 11.58L15.40 11.28L15.37 10.96L15.25 10.67L15.05 10.44L14.43 9.92L13.86 9.54L13.15 9.16L12.41 8.85L11.64 8.63L10.85 8.50L10.05 8.45L9.25 8.49L8.36 8.63L7.59 8.85L6.85 9.16L6.14 9.54L5.48 9.99L4.95 10.44L4.75 10.67L4.63 10.96L4.60 11.28L4.67 11.58L4.84 11.85L5.07 12.05L5.36 12.17L5.68 12.20L5.98 12.13L6.25 11.96L6.73 11.55L7.22 11.22ZM11.47 13.95L11.20 13.60L10.85 13.33L10.44 13.16L10.00 13.10L9.56 13.16L9.15 13.33L8.80 13.60L8.53 13.95L8.36 14.36L8.30 14.80L8.36 15.24L8.53 15.65L8.80 16.00L9.15 16.27L9.56 16.44L10.00 16.50L10.44 16.44L10.85 16.27L11.20 16.00L11.47 15.65L11.64 15.24L11.70 14.80L11.64 14.36Z",
    bank: "M10 2.2 17.5 6v1.6h-15V6ZM4 8.8h2v5H4Zm5 0h2v5H9Zm5 0h2v5h-2ZM2.8 15h14.4v2H2.8Z",
    wallet: "M4.5 4H14a1.5 1.5 0 0 1 1.5 1.5V6h-11a.5.5 0 0 0 0 1H16a1.5 1.5 0 0 1 1.5 1.5v6A1.5 1.5 0 0 1 16 16H4.5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Zm9.5 6.400a1.200 1.200 0 1 0 0 2.400 1.200 1.200 0 0 0 0-2.400Z",
    safety: "M9.72 2.08a.5.5 0 0 1 .56 0q2.9 1.94 6.3 2.43A.5.5 0 0 1 17 5v4.5c0 3.9-2.3 6.73-6.82 8.47a.5.5 0 0 1-.36 0C5.31 16.23 3 13.39 3 9.5V5a.5.5 0 0 1 .43-.5 15 15 0 0 0 6.3-2.42",
    book: "M6 2.5h9a1 1 0 0 1 1 1v10.3a.7.7 0 0 1-.7.7H6a1 1 0 0 0 0 1.8h9.3a.6.6 0 0 1 0 1.200H6A2.5 2.5 0 0 1 3.5 15V5A2.5 2.5 0 0 1 6 2.5Zm1.300 3v1.400h5.400V5.500Z",
    shop: "M7.6 2.6a.8.8 0 0 1 .3 1.100L6.400 7h7.200l-1.500-3.300a.8.8 0 1 1 1.400-.7L15.400 7h1.700a.9.9 0 0 1 .9 1.100l-1.600 7.700a1.500 1.500 0 0 1-1.500 1.200H5.100a1.500 1.500 0 0 1-1.500-1.200L2 8.100A.9.900 0 0 1 2.900 7h1.700l1.900-4a.8.8 0 0 1 1.100-.4Z",
    travel: "M6.5 2.5h7A2.5 2.5 0 0 1 16 5v7.5a2.5 2.5 0 0 1-1.9 2.4l1.3 1.9a.7.7 0 0 1-1.2.8L12.5 15h-5l-1.7 2.6a.7.7 0 0 1-1.2-.8l1.3-1.9A2.5 2.5 0 0 1 4 12.5V5a2.5 2.5 0 0 1 2.5-2.5ZM5.7 5v3.7h8.600V5Zm1.500 5.800a1.100 1.100 0 1 0 0 2.200 1.100 1.100 0 0 0 0-2.200Zm5.600 0a1.100 1.100 0 1 0 0 2.200 1.100 1.100 0 0 0 0-2.200Z",
    camera: "M10 2.5a6 6 0 0 1 3 11.200l1 2.300a1 1 0 0 1-.9 1.500H6.900A1 1 0 0 1 6 16l1-2.300A6 6 0 0 1 10 2.500Zm0 3a3 3 0 1 0 0 6 3 3 0 0 0 0-6Z",
    media: "M17.22 8.68a1.5 1.5 0 0 1 0 2.63l-10 5.5A1.5 1.5 0 0 1 5 15.5v-11A1.5 1.5 0 0 1 7.22 3.2z",
    power: "M7.21 2c-.47 0-.89.31-1.02.77l-2.25 7.87c-.2.68.32 1.36 1.02 1.36h1.27l-1.17 4.68c-.26 1.05 1.04 1.78 1.8 1l8.67-8.86c.65-.68.19-1.82-.76-1.82H12.2l1.26-3.6c.23-.69-.28-1.4-1-1.4z",
  };

  function drawing(sort) {
    const SVG = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(SVG, "svg");
    const path = document.createElementNS(SVG, "path");
    svg.setAttribute("viewBox", "0 0 20 20");
    svg.setAttribute("aria-hidden", "true");
    path.setAttribute("d", PICTURES[sort]);
    svg.append(path);
    return svg;
  }

  const hex = (tone) => `#${tone.toString(16).padStart(6, "0")}`;

  /** The logo of the website, or a coloured tile. */
  function face(item) {
    if (item.picture) return make("img", { className: "sign", src: item.picture, alt: "", draggable: false });
    const known = item.sort in PICTURES;
    const letter = (/[\p{L}\p{N}]/u.exec(item.name)?.[0] ?? "?").toUpperCase();
    const made = make("span", { className: "sort", ariaHidden: "true" }, known ? drawing(item.sort) : letter);
    made.style.setProperty("--tone", hex(item.tone));
    return made;
  }

  /** What a logo looks like from afar. Nothing for a grey one. */
  const tints = new Map();
  async function tintOf(picture) {
    const image = new Image();
    image.src = picture;
    await image.decode();
    const canvas = make("canvas", { width: 24, height: 24 });
    const paper = canvas.getContext("2d", { willReadFrequently: true });
    paper.drawImage(image, 0, 0, 24, 24);
    const { data } = paper.getImageData(0, 0, 24, 24);
    const sum = [0, 0, 0];
    let weights = 0;
    for (let at = 0; at < data.length; at += 4) {
      const one = data.subarray(at, at + 3);
      const vivid = Math.max(...one) - Math.min(...one);
      if (data[at + 3] < 128 || vivid <= 40) continue;
      weights += vivid;
      one.forEach((part, which) => (sum[which] += part * vivid));
    }
    return weights ? `rgb(${sum.map((part) => Math.round(part / weights)).join(" ")})` : "";
  }

  /** The light at the top of the card has the colour of the item. */
  async function tint(card, item) {
    const { id, picture, tone } = item;
    if (!picture) return card.style.setProperty("--tone", hex(tone));
    if (!tints.has(picture)) tints.set(picture, tintOf(picture).catch(() => ""));
    const found = await tints.get(picture);
    if (now.chosen === id) card.style.setProperty("--tone", found || "transparent");
  }

  /** The place of its group: as the streets are, and at the end without one. */
  function placeOf(item) {
    const at = now.streets.findIndex(({ id }) => id === streetOf(item));
    return at < 0 ? now.streets.length : at;
  }
  const sorted = (items) => [...items].sort((a, b) => placeOf(a) - placeOf(b));

  const view = make("div", { className: "shelves" });
  const foot = make("div", { className: "foot" });
  const element = make("div", { className: "library" }, view, foot);

  /** What is asked for: the name of a new group, or of the one with this id. */
  let naming = null;

  function name(known, save, remove) {
    const typed = make("input", { type: "text", value: known, required: true, maxLength: 40, ariaLabel: text("groupName"), placeholder: text("groupName"), autocomplete: "off" });
    const form = make(
      "form",
      { className: "naming" },
      typed,
      make("button", { type: "submit", className: "wide main", textContent: text("save") }),
      button("wide", text("cancel"), stop),
      remove,
    );
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      if (!(await save(typed.value))) return;
      naming = null;
      await refresh();
    });
    form.addEventListener("keydown", (event) => event.key === "Escape" && stop());
    queueMicrotask(() => typed.focus());
    return form;
  }

  function stop() {
    naming = null;
    draw(...drawn);
  }

  function thing(item, twins) {
    const why = item.leaked ? "leaked" : item.weak ? "weak" : twins.has(item.id) ? "twin" : "";
    const agents = agentsOf(item).length;
    const made = make(
      "button",
      { type: "button", className: "thing", onclick: () => open(item.id), draggable: true },
      make("span", { className: "face" }, face(item), why && make("i", { className: why, title: text(why), textContent: "!" })),
      make("b", { textContent: item.name }),
      make("small", { textContent: item.about }),
    );
    const says = [why && text(why), agents && text("agentsHere", `${agents}`)].filter(Boolean);
    if (says.length) made.setAttribute("aria-description", says.join(". "));
    made.dataset.item = item.id;
    if (item.id === now.chosen) made.setAttribute("aria-current", "true");
    made.addEventListener("dragstart", (event) => event.dataTransfer.setData(drag, item.id));
    return made;
  }

  /** An item can be dropped on a group. */
  function takes(made, street) {
    made.addEventListener("dragover", (event) => {
      if (!event.dataTransfer.types.includes(drag)) return;
      event.preventDefault();
      made.classList.add("over");
    });
    made.addEventListener("dragleave", (event) => made.contains(event.relatedTarget) || made.classList.remove("over"));
    made.addEventListener("drop", async (event) => {
      event.preventDefault();
      made.classList.remove("over");
      if (await manage({ call: "change", id: event.dataTransfer.getData(drag), change: { what: "street", street } })) await refresh();
    });
    return made;
  }

  let drawn = [[], false];
  let last = null;
  function draw(here, seeks) {
    drawn = [here, seeks];
    const { agent, leaked, street } = now.place;
    const whole = !seeks && !agent && !leaked && street === undefined;
    const twins = new Set(now.same.flat());
    const parts = [];
    if (!seeks && !whole) {
      const guest = now.agents.find(({ id }) => id === agent);
      const words = guest ? text("guestItems", called(guest.name)) : leaked ? text("leakedPasswords") : text("group");
      parts.push(make("div", { className: "only" }, make("span", { textContent: words }), button("link", text("showAll"), all)));
    }
    if (naming === "new") {
      // The town has a look for each street, and this may become one.
      parts.push(name("", async (typed) => manage({ call: "add_street", name: typed, style: await nextStyle(now.streets.map((one) => one.style)) })));
    }
    const groups = [...now.streets, { id: null, name: text("noGroup") }];
    for (const { id, name: title } of groups) {
      const items = here.filter((item) => streetOf(item) === id);
      if (!items.length && (id === null || !whole)) continue;
      const edit = id && small("edit", text("editGroup", title), () => {
        naming = naming === id ? null : id;
        draw(...drawn);
      });
      const remove = () => {
        const made = sure("wide danger", text("removeGroup"), async () => {
          if (!(await manage({ call: "remove_street", id }))) return;
          naming = null;
          await refresh();
        });
        made.title = text("itemsStay");
        return made;
      };
      const head = now.streets.length ? make("h2", {}, make("span", { textContent: title }), make("small", { textContent: items.length }), edit || null) : null;
      const form = id && naming === id ? name(title, (typed) => manage({ call: "rename_street", id, name: typed }), remove()) : null;
      const inside = items.length ? make("div", { className: "things" }, ...items.map((item) => thing(item, twins))) : make("p", { textContent: text("emptyGroup") });
      parts.push(takes(make("section", { ariaLabel: title }, head, form, inside), id));
    }
    if (!here.length && !whole) parts.push(make("p", { className: "none", textContent: text("noMatch") }));

    const focused = document.activeElement?.closest?.(".thing")?.dataset.item;
    const top = view.scrollTop;
    view.replaceChildren(...parts);
    view.scrollTop = top;
    if (focused) view.querySelector(`[data-item="${CSS.escape(focused)}"]`)?.focus({ preventScroll: true });

    // The card takes room, and the lines break elsewhere.
    if (last !== now.chosen) requestAnimationFrame(() => view.querySelector("[aria-current]")?.scrollIntoView({ block: "nearest" }));
    last = now.chosen;

    const stolen = now.items.filter((item) => item.leaked).length;
    foot.replaceChildren(
      ...[
        make("span", { textContent: text(now.items.length === 1 ? "oneItem" : "countItems", `${now.items.length}`) }),
        stolen && button("link danger", text("countLeaked", `${stolen}`), () => {
          now.place = { leaked: true };
          go("items");
        }),
        now.twice.length && button("link", text("countTwice", `${now.twice.length}`), () => go("twice")),
        button("link quiet", text("addGroup"), () => {
          naming = "new";
          view.scrollTop = 0;
          draw(...drawn);
        }),
      ].filter(Boolean),
    );
  }

  /** The arrow keys go through the things as they stand. */
  view.addEventListener("keydown", (event) => {
    const from = event.target.closest?.(".thing");
    if (!from || !event.key.startsWith("Arrow")) return;
    event.preventDefault();
    const things = [...view.querySelectorAll(".thing")];
    const at = things.indexOf(from);
    let next = { ArrowRight: things[at + 1], ArrowLeft: things[at - 1] }[event.key];
    if (event.key === "ArrowUp" || event.key === "ArrowDown") {
      const way = event.key === "ArrowDown" ? 1 : -1;
      const here = from.getBoundingClientRect();
      const boxes = things.map((one) => [one, one.getBoundingClientRect()]).filter(([, box]) => (box.top - here.top) * way > 20);
      const far = ([, box]) => Math.abs(box.top - here.top) * 1000 + Math.abs(box.left - here.left);
      next = boxes.sort((a, b) => far(a) - far(b))[0]?.[0];
    }
    if (!next) return;
    next.focus();
    next.scrollIntoView({ block: "nearest" });
    open(next.dataset.item);
  });

  /** Nothing of the vault stays when it is locked. */
  function clear() {
    drawn = [[], false];
    naming = last = null;
    tints.clear();
    view.replaceChildren();
    foot.replaceChildren();
  }

  return { element, draw, clear, face, tint, sorted };
};
