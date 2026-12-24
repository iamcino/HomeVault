// The material that everything is made of, the same ones as in the app. Runs in
// the head of a page, so that nothing is seen in the wrong one first.

globalThis.homeVaultLook = (() => {
  const NAMES = ["porcelain", "glass", "paper", "ink", "wool"];
  const root = document.documentElement;

  /** Christmas is offered from the first of December to the sixth of January. */
  const isSeason = (day = new Date()) => day.getMonth() === 11 || (day.getMonth() === 0 && day.getDate() <= 6);
  const offered = () => (isSeason() ? NAMES : NAMES.slice(0, 4));

  /** Once the season is over, the one from before comes back. */
  function chosen() {
    const all = offered();
    return [localStorage.material, localStorage.before].find((name) => all.includes(name)) ?? NAMES[0];
  }

  /** What is under the icons, by the icon. It is empty where there is no page. */
  function paint(svg, name = svg.dataset.glyph) {
    svg.dataset.glyph = name;
    const paths = globalThis.homeVaultGlyphs[name][NAMES.indexOf(svg.dataset.as ?? root.dataset.material)];
    svg.replaceChildren(
      ...paths.map((d, at) => {
        const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
        path.setAttribute("d", d);
        path.setAttribute("class", ["line", "body", "pane"][at]);
        return path;
      }),
    );
  }

  function wear() {
    root.dataset.material = chosen();
    for (const svg of document.querySelectorAll("svg[data-glyph]")) paint(svg);
  }

  function choose(name) {
    keep(name);
    // For lists inside of web pages, which cannot read what is kept here.
    chrome.storage.local.set({ material: name, before: localStorage.before ?? NAMES[0] });
  }

  function keep(name) {
    if (!NAMES.includes(name) || name === localStorage.material) return;
    if (name === "wool") localStorage.before = chosen();
    localStorage.material = name;
    wear();
  }

  wear();
  // The app on this computer may have changed it, see link.js.
  chrome.storage.local.get("material").then(({ material }) => keep(material));
  chrome.storage.local.onChanged.addListener(({ material }) => keep(material?.newValue));
  addEventListener("storage", wear);
  // Colour and light start where the finger is. With a key, in the middle.
  addEventListener(
    "pointerdown",
    (event) => {
      const touched = event.target.closest?.("button, .pick, .field, summary, .material");
      if (!touched) return;
      const box = touched.getBoundingClientRect();
      touched.style.setProperty("--x", `${event.clientX - box.left}px`);
      touched.style.setProperty("--y", `${event.clientY - box.top}px`);
    },
    true,
  );
  return { offered, chosen, choose, paint };
})();
