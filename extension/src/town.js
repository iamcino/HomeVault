// The town in the extension's own page: every item is a house, and every
// street a group. The painter and the plan are those of the app.

globalThis.homeVaultTown = ({ enter, drop }) => {
  const { text, make, icon } = globalThis.homeVault;
  const look = globalThis.homeVaultLook;
  const KINDS = ["porcelain", "glass", "paper", "ink", "wool", "lacquer"];
  const dark = matchMedia("(prefers-color-scheme: dark)");
  /** Room around each picture for its shadow. */
  const MARGIN = 18;
  const NEAR = 2.4;

  // --- the painter ----------------------------------------------------------------

  let worker;
  const waiting = new Map();
  let last = 0;
  function paint(method, ...args) {
    if (!worker) {
      worker = new Worker("town-worker.js", { type: "module" });
      worker.onmessage = ({ data: { id, made, failed } }) => {
        const { resolve, reject } = waiting.get(id);
        waiting.delete(id);
        if (failed) reject(new Error(failed));
        else resolve(made);
      };
    }
    return new Promise((resolve, reject) => {
      waiting.set(++last, { resolve, reject });
      worker.postMessage({ id: last, method, args });
    });
  }

  /** Puts a picture on a canvas, unless it is there already. What was there
      stays until the new one is ready. */
  async function show(canvas, method, large, ...args) {
    const all = [method, KINDS.indexOf(look.chosen()), dark.matches, large, ...args];
    const key = all.join();
    if (canvas.dataset.key === key) return;
    canvas.dataset.key = key;
    const picture = await paint(...all).catch(() => null);
    if (picture && canvas.dataset.key === key) {
      canvas.width = picture.width;
      canvas.height = picture.height;
      canvas.getContext("2d").drawImage(picture, 0, 0);
    }
    picture?.close();
  }

  // --- what stands there --------------------------------------------------------------

  const world = make("div", { className: "world" });
  const lights = make("div", { className: "land", ariaHidden: "true" });
  const threads = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  threads.setAttribute("class", "threads");
  threads.setAttribute("aria-hidden", "true");
  threads.append(document.createElementNS("http://www.w3.org/2000/svg", "path"));
  const signs = make("div", { className: "signs", ariaHidden: "true" });
  const town = make("section", { className: "town", role: "group", label: text("town") }, world);
  town.removeAttribute("title");
  world.append(lights, threads, signs);

  /** The canvases of the land, by what they are. */
  const land = new Map();
  /** The houses, by the number of their item. */
  const homes = new Map();
  let state = { items: [], streets: [], same: [] };
  let plan = null;
  let pan = 0;
  let room = 0;

  const seed = (id) => Number.parseInt(id.slice(-8), 16);
  const LATELY = 7 * 86400;

  /** The streets with their houses. Those on no street come last. */
  function blocks() {
    const known = new Set(state.streets.map((street) => street.id));
    const on = (id) => state.items.filter((item) => (known.has(item.street) ? item.street : null) === id);
    const all = state.streets.map((street) => ({ street, list: on(street.id) }));
    const rest = on(null);
    if (rest.length || !all.length) all.push({ street: null, list: rest });
    return all;
  }

  let turn = 0;
  async function draw(next) {
    state = next;
    const mine = ++turn;
    const all = blocks();
    const where = new Map(all.flatMap(({ list }, street) => list.map((item, house) => [item.id, [street, house]])));
    const now = Date.now() / 1000;
    const looks = (street) => (item) => ({
      style: street?.style ?? null,
      seed: seed(item.id),
      times: item.times,
      lit: item.last + LATELY > now,
      ajar: item.weak || !!item.leaked,
    });
    const isAway = new Set(state.items.filter((item) => item.away).map((item) => item.id));
    const pairs = state.same.flatMap((ids) => ids.slice(1).map((id, at) => [ids[at], id]));
    const near = state.items.filter((item) => (state.chosen && !state.seeks ? item.id === state.chosen : !item.away));
    const looksAt = state.chosen || isAway.size ? near.map((item) => where.get(item.id)) : null;
    const street = state.street === undefined ? -1 : all.findIndex((one) => (one.street?.id ?? null) === state.street);
    const wanted = {
      streets: all.map(({ street, list }) => list.map(looks(street))),
      pairs: pairs.filter(([a, b]) => !isAway.has(a) || !isAway.has(b)).map((pair) => pair.map((id) => where.get(id))),
      street: street < 0 ? null : street,
      houses: state.chosen || state.seeks || street < 0 ? looksAt : null,
    };
    const made = JSON.parse(await paint("plan", JSON.stringify(wanted)));
    if (mine !== turn) return;
    plan = made;
    plan.houses = plan.houses.map((spot) => ({ ...spot, item: all[spot.street].list[spot.house] }));
    plan.signs = all.length > 1 ? all.map(({ street }, at) => [street?.name ?? text("noStreet"), ...plan.signs[at]]) : [];
    build();
    place();
  }

  function build() {
    const gone = new Set(homes.keys());
    for (const spot of plan.houses) {
      const { item } = spot;
      gone.delete(item.id);
      let home = homes.get(item.id);
      if (!home) homes.set(item.id, (home = house(item.id)));
      home.tell(item);
      home.spot = spot;
    }
    for (const id of gone) {
      homes.get(id).element.remove();
      homes.delete(id);
    }
    // In the order of the plan, which is from the far ones to the near ones.
    for (const spot of plan.houses) {
      const { element } = homes.get(spot.item.id);
      element.style.zIndex = spot.row * 3 + 2;
      if (element.parentNode !== world) world.append(element);
    }
    threads.firstChild.setAttribute("d", plan.threads);
    threads.setAttribute("viewBox", `0 0 ${plan.width} ${plan.height}`);
    signs.replaceChildren(
      ...plan.signs.map(([name, x, y]) => {
        const sign = make("span", { textContent: name });
        sign.style.left = `${(x / plan.width) * 100}%`;
        sign.style.top = `${(y / plan.height) * 100}%`;
        return sign;
      }),
    );
  }

  function house(id) {
    const canvas = make("canvas");
    const name = make("span", { className: "name" });
    const element = make("button", { type: "button", className: "house", draggable: true }, canvas, name);
    element.dataset.item = id;
    element.addEventListener("click", () => enter(id));
    element.addEventListener("dragstart", (event) => {
      event.dataTransfer.setData(drop, id);
      event.dataTransfer.effectAllowed = "move";
    });
    element.addEventListener("focus", () => bring(id));
    const tell = (item) => {
      name.textContent = item.name;
      element.setAttribute("aria-label", item.name);
      element.title = item.about;
      const more = [item.about, item.leaked ? text("leaked") : item.weak ? text("weak") : "", item.agents ? text("agentsHere", `${item.agents}`) : ""];
      element.setAttribute("aria-description", more.filter(Boolean).join(". "));
      element.toggleAttribute("inert", !!item.away);
      if (item.id === state.chosen) element.setAttribute("aria-current", "true");
      else element.removeAttribute("aria-current");
      for (const old of element.querySelectorAll(".lantern, .sign")) old.remove();
      if (item.agents) element.append(make("span", { className: "lantern" }, icon("agent")));
      if (item.logo) element.append(make("img", { className: "sign", src: item.logo, alt: "" }));
    };
    return { element, canvas, tell };
  }

  // --- the camera ---------------------------------------------------------------------

  const clamp = (value, low, high) => Math.min(high, Math.max(low, value));

  function place() {
    if (!plan || !town.clientWidth) return;
    const [width, height] = [town.clientWidth, town.clientHeight];
    const whole = clamp(Math.min(width / plan.width, (height - 24) / (plan.height - 30)), width < 700 ? 0.55 : 0.5, 1.7);
    const { view } = plan;
    const near = view ? clamp(Math.min((width * 0.94) / view[2], (height - 60) / view[3]), whole, NEAR) : whole;
    const all = plan.width * near;
    room = view ? 0 : Math.max(0, (all - width) / 2);
    pan = clamp(pan, -room, room);
    let left = view ? width / 2 - view[0] * near : (width - all) / 2 + pan;
    if (all > width) left = clamp(left, width - all, 0);
    else left = (width - all) / 2;
    const foot = plan.height * near;
    const top = view ? Math.max(height * 0.54 - view[1] * near, height - foot) : height - 12 - foot;

    // Everything is laid out for the whole town, and the camera only moves and
    // enlarges it. So nothing is laid out again on the way.
    const at = (element, x, y, w, h) => {
      Object.assign(element.style, { left: `${x * whole}px`, top: `${y * whole}px`, width: `${w * whole}px`, height: `${h * whole}px` });
    };
    world.style.width = `${plan.width * whole}px`;
    world.style.height = `${plan.height * whole}px`;
    world.style.transform = `translate(${left}px, ${top}px) scale(${near / whole})`;
    world.style.setProperty("--closer", near / whole);
    world.style.setProperty("--whole", whole);
    const sharp = (large) => clamp(Math.ceil(near * large * devicePixelRatio * 2) / 2, 1, 3);

    const drawn = !matchMedia("(forced-colors: active)").matches;
    lights.hidden = !drawn;
    const used = new Set();
    const piece = (key, layer, box, method, large, ...args) => {
      used.add(key);
      let canvas = land.get(key);
      if (!canvas) {
        land.set(key, (canvas = make("canvas", { ariaHidden: "true" })));
        world.append(canvas);
      }
      canvas.style.zIndex = layer;
      at(canvas, ...box);
      show(canvas, method, large, ...args);
    };
    if (drawn) {
      // The hills go on where the town ends.
      const wide = Math.ceil(Math.max(plan.width, (width + 40) / whole) / 50) * 50;
      const large = clamp(Math.round((2200 / wide) * 8) / 8, 0.5, 1);
      plan.rows.forEach((y, row) => {
        const hill = Math.min(row, 2);
        const box = [(plan.width - wide) / 2 - 58, y - [122, 146, 142][hill], wide + 116, [666, 558, 396][hill]];
        piece(`hill ${row}`, row * 3, box, "hill", large, hill, wide);
      });
      // It would stand behind what is told of the house.
      if (!state.chosen) piece("disc", 0, [plan.width * 0.74 - 18, -6, 108, 108], "disc", sharp(1));
      // Christmas or Tết.
      const feast = ["wool", "lacquer"].includes(look.chosen()) && state.items.length > 0;
      if (feast) piece("decor", 1, [plan.square - 83, plan.rows[0] - 208, 166, 226], "decor", sharp(1), 1);
      plan.trees.forEach(({ kind, x, y, size, row, roomy }, number) => {
        if (feast && row < 2 && Math.abs(x - plan.square) < 62) return;
        piece(`tree ${number}`, Math.max(row - 1, 0) * 3 + 1, [x - 40 * size, y - 78 * size, 80 * size, 96 * size], "tree", sharp(1.15), kind);
        if (!feast || !roomy) return;
        const man = number % 2 === 1;
        const [w, h, big] = man ? [80, 96, 1.05] : [90, 76, 0.8];
        piece(`gift ${number}`, row * 3 - 2, [x + 26 - MARGIN * big, y + 4 - (h - MARGIN) * big, w * big, h * big], "decor", sharp(1), man ? 2 : 3);
      });
    }
    for (const [key, canvas] of land) {
      if (used.has(key)) continue;
      canvas.remove();
      land.delete(key);
    }

    for (const { element, canvas, spot } of homes.values()) {
      const { x, y, large, item } = spot;
      const [w, h] = [spot.width * large, spot.height * large];
      at(element, x - w / 2, y - h, w, h);
      element.style.setProperty("--room", spot.room - 6);
      const edge = MARGIN * large;
      Object.assign(canvas.style, {
        left: `${-edge * whole}px`,
        top: `${-edge * whole}px`,
        width: `${(w + 2 * edge) * whole}px`,
        height: `${(h + 2 * edge) * whole}px`,
      });
      const now = Date.now() / 1000;
      show(canvas, "house", item.away ? 1 : sharp(large), spot.style, seed(item.id), spot.grown, item.last + LATELY > now, item.weak || !!item.leaked);
    }
  }

  /** So that a house that has the focus can be seen. */
  function bring(id) {
    const spot = homes.get(id)?.spot;
    if (!spot || !room) return;
    const at = (spot.x / plan.width - 0.5) * (2 * room + town.clientWidth);
    pan = clamp(-at, -room, room);
    place();
  }

  // A town that is wider than the page is pulled along.
  town.addEventListener("pointerdown", (event) => {
    if (!room || event.button || event.target.closest(".house")) return;
    const start = pan - event.clientX;
    const move = ({ clientX }) => {
      pan = start + clientX;
      place();
    };
    town.setPointerCapture(event.pointerId);
    world.classList.add("pulled");
    town.addEventListener("pointermove", move);
    const end = () => {
      town.removeEventListener("pointermove", move);
      world.classList.remove("pulled");
    };
    town.addEventListener("pointerup", end, { once: true });
    town.addEventListener("pointercancel", end, { once: true });
  });
  town.addEventListener("wheel", (event) => {
    if (!room) return;
    event.preventDefault();
    pan -= event.deltaX + event.deltaY;
    place();
  }, { passive: false });

  new ResizeObserver(place).observe(town);
  dark.addEventListener("change", place);
  new MutationObserver(place).observe(document.documentElement, { attributeFilter: ["data-material"] });

  /** Nothing of the vault stays on the page. */
  function clear() {
    turn++;
    state = { items: [], streets: [], same: [] };
    plan = null;
    for (const { element } of homes.values()) element.remove();
    homes.clear();
    signs.replaceChildren();
  }

  return { element: town, draw, clear, nextStyle: (used) => paint("next_style", Uint8Array.from(used)) };
};
