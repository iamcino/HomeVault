// The pages of the extension, served by the server itself. Here is what they
// otherwise get from the browser.

/** The server that these pages belong to. */
globalThis.homeVaultHere = location.origin;

/** Unless people want to be remembered here, they are logged out when they close
    the tab, and nothing of the vault goes to the disk. */
globalThis.homeVaultStore = (() => {
  const LOGIN = "session";
  const kept = new Map();
  const tab = {
    get: (key) => (key === LOGIN ? (sessionStorage.getItem(LOGIN) ?? undefined) : kept.get(key)),
    put: (key, value) => (key === LOGIN ? sessionStorage.setItem(LOGIN, value) : void kept.set(key, value)),
    remove: (key) => (key === LOGIN ? sessionStorage.removeItem(LOGIN) : void kept.delete(key)),
    clear: () => {
      sessionStorage.removeItem(LOGIN);
      kept.clear();
    },
  };
  // From before this was a choice.
  if (!localStorage.remember) indexedDB.deleteDatabase("home-vault");
  return () => (localStorage.remember ? null : tab);
})();

globalThis.chrome = (() => {
  const language = () => localStorage.language ?? (navigator.language.toLowerCase().startsWith("vi") ? "vi" : "en");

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
      getUILanguage: language,
      getMessage: (key, parts = []) => (globalThis.homeVaultWords[language()][key] ?? "").replace(/\$(\d)/g, (_, at) => parts[at - 1] ?? ""),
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
function again(name) {
  const script = document.createElement("script");
  script.src = name;
  script.onload = () => script.remove();
  document.head.append(script);
}
addEventListener("home-vault-setup", (event) => {
  event.preventDefault();
  document.body.className = "setup";
  again("setup.js");
});

/** Says everything in another language. Loading the page would lock the vault. */
globalThis.homeVaultSpeak = (language) => {
  localStorage.language = language;
  dispatchEvent(new Event("home-vault-stop"));
  document.body.className = "vault";
  again("vault.js");
};
addEventListener("home-vault-open", (event) => {
  event.preventDefault();
  history.replaceState(null, "", location.pathname);
  document.body.className = "vault";
});
