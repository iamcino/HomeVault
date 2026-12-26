// The pages of the extension, served by the server itself. Here is what they
// otherwise get from the browser.

/** The server that these pages belong to. */
globalThis.homeVaultHere = location.origin;

globalThis.chrome = (() => {
  const language = navigator.language.toLowerCase().startsWith("vi") ? "vi" : "en";
  const words = globalThis.homeVaultWords[language];

  // The key of the open vault is only in the memory of this page. Browsers may
  // write everything else to the disk, so a page that is loaded again is locked.
  const kept = new Map();
  const session = {
    get: async (names) => Object.fromEntries(names.filter((name) => kept.has(name)).map((name) => [name, kept.get(name)])),
    set: async (values) => Object.entries(values).forEach(([name, value]) => kept.set(name, value)),
    remove: async (names) => names.forEach((name) => kept.delete(name)),
  };
  // The material is in localStorage already, see look.js.
  const local = { get: async () => ({}), set: async () => {}, onChanged: { addListener() {} } };

  return {
    i18n: {
      getUILanguage: () => language,
      getMessage: (key, parts = []) => (words[key] ?? "").replace(/\$(\d)/g, (_, at) => parts[at - 1] ?? ""),
    },
    storage: { session, local },
    action: {
      setBadgeText: async ({ text }) => {
        document.title = text ? `(${text}) Home Vault` : "Home Vault";
      },
    },
    runtime: {
      getManifest: () => ({ permissions: [] }),
      sendMessage: async (message) => (await import("./answers.js")).answer(message),
    },
    tabs: {
      // Only for a password that was forgotten.
      create: ({ url }) => {
        history.replaceState(null, "", new URL(url, location.href).hash);
        dispatchEvent(new Event("home-vault-setup", { cancelable: true }));
      },
    },
  };
})();

// Logging in and the vault are one page here, because the key would not
// survive the way from one to another.
addEventListener("home-vault-setup", (event) => {
  event.preventDefault();
  document.body.className = "setup";
  const script = document.createElement("script");
  script.src = "setup.js";
  script.onload = () => script.remove();
  document.head.append(script);
});
addEventListener("home-vault-open", (event) => {
  event.preventDefault();
  history.replaceState(null, "", location.pathname);
  document.body.className = "vault";
});
