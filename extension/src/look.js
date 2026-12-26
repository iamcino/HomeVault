// The material that everything is made of, the same ones as in the app. Runs in
// the head of a page, so that nothing is seen in the wrong one first.

globalThis.homeVaultLook = (() => {
  const NAMES = ["porcelain", "glass", "paper", "ink", "wool", "lacquer"];
  const root = document.documentElement;

  // The seasons are in season.js.
  const offered = () => NAMES.filter((name, at) => at < 4 || name === homeVaultSeason());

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

  // Light or dark: as the computer has it, or as people want it here. The rules
  // for the dark are all in one kind of block, which counts always or never.
  const system = matchMedia("(prefers-color-scheme: dark)");
  const TONES = ["light", "dark", "system"];
  const blocks = [...document.styleSheets]
    .flatMap((sheet) => [...sheet.cssRules])
    .filter((rule) => rule.media?.mediaText.includes("prefers-color-scheme"));
  const tone = () => (TONES.includes(localStorage.tone) ? localStorage.tone : "system");
  const isDark = () => (tone() === "system" ? system.matches : tone() === "dark");

  function chooseTone(name) {
    localStorage.tone = name;
    wear();
  }

  function wear() {
    root.dataset.material = chosen();
    root.dataset.tone = isDark() ? "dark" : "light";
    for (const rule of blocks) rule.media.mediaText = isDark() ? "all" : "not all";
    for (const svg of document.querySelectorAll("svg[data-glyph]")) paint(svg);
  }

  function choose(name) {
    keep(name);
    // For lists inside of web pages, which cannot read what is kept here.
    chrome.storage.local.set({ material: name, before: localStorage.before ?? NAMES[0] });
  }

  function keep(name) {
    if (!NAMES.includes(name) || name === localStorage.material) return;
    if (NAMES.indexOf(name) > 3) localStorage.before = chosen();
    localStorage.material = name;
    wear();
  }

  wear();
  // The app on this computer may have changed it, see link.js.
  chrome.storage.local.get("material").then(({ material }) => keep(material));
  chrome.storage.local.onChanged.addListener(({ material }) => keep(material?.newValue));
  addEventListener("storage", wear);
  system.addEventListener("change", wear);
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
  return { offered, chosen, choose, paint, TONES, tone, isDark, chooseTone };
})();
