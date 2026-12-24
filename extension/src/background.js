// Between the pages and the app. Pages say what they want, but never who they
// are: that comes from the browser.

import "./glyphs.js";
import { Away, ask, forget, kind, link, server, show, status } from "./source.js";

const OWN = chrome.runtime.getURL("");
/** Passkey questions that people have to answer, by number. */
const questions = new Map();
/** What people typed into a page, for a moment, by tab. */
const typed = new Map();
/** Work on that, by tab. */
const remembering = new Map();
const TYPED_LASTS = 2 * 60 * 1000;
let lastQuestion = 0;

const hostOf = (url) => new URL(url).hostname;

/** The page itself, or a part of it from the same place. */
function isOwnPart(sender) {
  if (sender.frameId === 0) return true;
  try {
    return new URL(sender.url).origin === new URL(sender.tab.url).origin;
  } catch {
    return false;
  }
}

async function browserName() {
  const info = await globalThis.browser?.runtime?.getBrowserInfo?.();
  if (info?.name) return info.name;
  const brands = navigator.userAgentData?.brands ?? [];
  const known = brands.find(({ brand }) => !/not.?a.?brand|^chromium$/i.test(brand));
  return known?.brand ?? "Chromium";
}

async function deviceName() {
  const { os } = await chrome.runtime.getPlatformInfo();
  const systems = { win: "Windows", mac: "macOS", linux: "Linux", cros: "ChromeOS" };
  return `${await browserName()}, ${systems[os] ?? os}`;
}

/** Failures as data, because errors do not pass between parts of an extension. */
async function safely(work) {
  try {
    return await work;
  } catch (why) {
    return why instanceof Away ? { state: why.state } : { failed: why.message, kind: why.kind };
  }
}

// --- passkeys ---------------------------------------------------------------

const NATIVE = { native: true };
const nameOfError = (name, message) => ({ error: { name, message } });

async function passkey(message, sender) {
  if (!isOwnPart(sender)) return NATIVE;
  const { state } = await status().catch(() => NATIVE);
  if (!["open", "locked", "closed"].includes(state)) return NATIVE;
  const { kind, options } = message;
  const url = sender.url;
  if (kind === "create" && !options.algorithms.includes(-7)) return NATIVE;
  const question = { kind, options, url, tab: sender.tab.id, token: message.token, items: [] };
  if (state === "open") {
    const early = await prepare(question).catch(() => NATIVE);
    if (early) return early;
    question.prepared = true;
  }
  // One at a time for each page.
  for (const other of questions.values()) {
    if (other.tab === question.tab) other.answer(nameOfError("NotAllowedError", "Another request came."));
  }
  const id = ++lastQuestion;
  return new Promise((resolve) => {
    question.answer = (result) => {
      if (!questions.delete(id)) return;
      resolve(result);
      if (question.window) chrome.windows.remove(question.window).catch(() => {});
    };
    questions.set(id, question);
    const size = { width: 420, height: kind === "create" ? 460 : 400 };
    chrome.windows
      .create({ url: `confirm.html#${id}`, type: "popup", ...size })
      .then((window) => {
        question.window = window.id;
        if (!questions.has(id)) chrome.windows.remove(window.id).catch(() => {});
      });
  });
}

/** Looks what the vault has. Gives an answer when people need not be asked. */
async function prepare(question) {
  const { kind, options, url } = question;
  const find = (allow) => ask({ call: "passkeys", url, rp_id: options.rpId, allow });
  if (kind === "get") {
    question.items = (await find(options.allow)).items;
    return question.items.length ? null : NATIVE;
  }
  if (options.exclude.length && (await find(options.exclude)).items.length) {
    return nameOfError("InvalidStateError", "There is a passkey for this account already.");
  }
  question.items = (await ask({ call: "logins", url })).items;
  return null;
}

const sign = (url, options, id) =>
  ask({ call: "sign_passkey", url, rp_id: options.rpId, challenge: options.challenge, id });

async function decide(question, choice) {
  const { kind, options, url } = question;
  if (kind === "get") return { done: await sign(url, options, choice) };
  const done = await ask({
    call: "new_passkey",
    url,
    rp_id: options.rpId,
    rp_name: options.rpName,
    user_id: options.userId,
    user_name: options.userName,
    challenge: options.challenge,
    exclude: options.exclude,
    id: choice || null,
  });
  return { done };
}

chrome.windows.onRemoved.addListener((window) => {
  for (const question of questions.values()) {
    if (question.window === window) question.answer(nameOfError("NotAllowedError", "It was cancelled."));
  }
});

// --- logins that are not in the vault yet ------------------------------------

/** User names from the step before the password, by tab. */
const names = new Map();

async function remember({ username, password }, sender) {
  if (!isOwnPart(sender) || !(await kind())) return;
  const url = sender.url;
  const tab = sender.tab.id;
  if (!password) {
    if (username) names.set(tab, { username, host: hostOf(url) });
    return;
  }
  const before = names.get(tab);
  if (!username && before?.host === hostOf(url)) username = before.username;
  const { items } = await ask({ call: "logins", url });
  // Pages for changing a password often do not say whose it is.
  if (!username && items.length > 1) return;
  const same = username
    ? items.find((item) => item.username.toLowerCase() === username.toLowerCase())
    : items[0];
  if (same) {
    const { password: saved } = await ask({ call: "fill", url, id: same.id });
    if (saved === password) return;
  }
  const offer = { url, username, password, id: same?.id ?? null, name: same?.name ?? hostOf(url) };
  typed.set(sender.tab.id, offer);
  setTimeout(() => typed.get(sender.tab.id) === offer && typed.delete(sender.tab.id), TYPED_LASTS);
  chrome.tabs.sendMessage(sender.tab.id, { type: "offer", offer: shown(offer) }, { frameId: 0 }).catch(() => {});
}

const shown = ({ username, id, name }) => ({ username, name, change: !!id });

chrome.tabs.onRemoved.addListener((tab) => {
  typed.delete(tab);
  names.delete(tab);
  remembering.delete(tab);
});

// --- what the parts of the extension ask --------------------------------------

/** What the list in web pages draws, in the material that people chose. */
const IN_LISTS = ["check", "clock", "close", "generate", "house", "key", "lock", "user"];
const MATERIALS = ["porcelain", "glass", "paper", "ink", "wool"];

async function look() {
  const { material, before } = await chrome.storage.local.get(["material", "before"]);
  const today = new Date();
  const season = today.getMonth() === 11 || (today.getMonth() === 0 && today.getDate() <= 6);
  const at = Math.max(0, MATERIALS.indexOf(material === "wool" && !season ? before : material));
  const drawings = IN_LISTS.map((name) => [name, globalThis.homeVaultGlyphs[name][at]]);
  return { material: MATERIALS[at], drawings: Object.fromEntries(drawings) };
}

const fromPages = {
  look,
  paired: async (_, sender) => ({ paired: isOwnPart(sender) && !!(await kind()) }),
  passkey,
  abort: async ({ token }, sender) => {
    for (const question of questions.values()) {
      if (question.tab === sender.tab.id && question.token === token) {
        question.answer(nameOfError("AbortError", "The page cancelled it."));
      }
    }
  },
  /** For the list under a field. */
  choices: async ({ conditional }, sender) => {
    if (!isOwnPart(sender)) return { state: "unpaired" };
    const now = await status();
    if (now.state !== "open") return now;
    const { items } = await ask({ call: "logins", url: sender.url });
    const passkeys = conditional ? (await prepareList(conditional, sender.url)) : [];
    return { ...now, items, passkeys, site: hostOf(sender.url) };
  },
  "use-passkey": async ({ options, id }, sender) => {
    if (!isOwnPart(sender)) return {};
    return { done: await sign(sender.url, options, id) };
  },
  fill: ({ id }, sender) => {
    if (!isOwnPart(sender)) return {};
    return ask({ call: "fill", url: sender.url, id });
  },
  generate: () => ask({ call: "generate" }),
  typed: async (message, sender) => {
    const work = remember(message, sender).catch(() => {});
    remembering.set(sender.tab.id, work);
    await work;
    return {};
  },
  /** A page that just opened asks whether there is something to save. */
  "any-offer": async (_, sender) => {
    // The page before may have told it only just now.
    await remembering.get(sender.tab.id);
    const offer = typed.get(sender.tab.id);
    return { offer: offer && sender.frameId === 0 ? shown(offer) : null };
  },
  "answer-offer": async ({ yes }, sender) => {
    const offer = typed.get(sender.tab.id);
    typed.delete(sender.tab.id);
    if (yes && offer) {
      const { url, id, username, password } = offer;
      await ask({ call: "save", url, id, username, password });
    }
    return {};
  },
  show: async () => {
    await show();
    return {};
  },
};

const prepareList = async (options, url) =>
  (await ask({ call: "passkeys", url, rp_id: options.rpId, allow: options.allow })).items;

async function needOpen() {
  const { by, state } = await status();
  if (by !== "server" || state !== "open") throw new Away(state);
}

const fromOwnWindows = {
  status,
  pair: async ({ code }) => {
    await link.pair(code, await browserName());
    return { state: "open" };
  },
  login: async ({ values }) => {
    return server.login({ ...values, device: await deviceName() });
  },
  "send-login-code": async ({ half }) => {
    await server.sendLoginCode(half);
    return {};
  },
  "finish-login": (values) => server.finishLogin(values),
  register: async ({ values }) => server.register({ ...values, device: await deviceName() }),
  "ask-reset": async ({ values }) => {
    await server.askReset(values);
    return {};
  },
  recover: async ({ values }) => server.recover({ ...values, device: await deviceName() }),
  unlock: async ({ password }) => {
    await server.unlock(password);
    return { state: "open" };
  },
  lock: async () => {
    await server.lock();
    return {};
  },
  manage: async ({ ask: call }) => {
    await needOpen();
    return server.manage(call);
  },
  second: async () => {
    await needOpen();
    return server.second();
  },
  "new-totp": async () => {
    await needOpen();
    return server.newTotp();
  },
  "change-second": async ({ password, change }) => {
    await needOpen();
    return server.changeSecond(password, change);
  },
  asks: async () => {
    await needOpen();
    return server.asks();
  },
  answer: async ({ password, id, reply }) => {
    await needOpen();
    await server.answer(password, id, reply);
    return {};
  },
  uses: async () => {
    await needOpen();
    return { uses: await server.uses() };
  },
  "check-leaks": async ({ on }) => {
    await needOpen();
    return server.setLeaks(on);
  },
  "change-password": async ({ old, password }) => {
    await needOpen();
    await server.changePassword(old, password);
    return {};
  },
  devices: async () => {
    await needOpen();
    return server.devices();
  },
  "log-out-device": async ({ id }) => {
    await needOpen();
    await server.logOutDevice(id);
    return {};
  },
  export: async ({ password, table }) => {
    await needOpen();
    return { file: await server.exported(password, table) };
  },
  account: () => server.account(),
  settings: () => server.settings(),
  change: async ({ wanted }) => {
    await server.change(wanted);
    return {};
  },
  forget: async () => {
    await forget();
    return {};
  },
  show: async () => {
    await show();
    return {};
  },
  "save-code": ({ url, id, username, totp }) => ask({ call: "save_code", url, id, username, totp }),
  logins: ({ url }) => ask({ call: "logins", url }),
  copy: ({ url, id, field }) => ask({ call: "copy", url, id, field }),
  "fill-page": async ({ url, id, tab }) => {
    const values = await ask({ call: "fill", url, id });
    // The page checks that it is still the one that was asked for.
    return chrome.tabs.sendMessage(tab, { type: "fill", url, values }, { frameId: 0 });
  },
  question: async ({ id }) => {
    const question = questions.get(id);
    if (!question) return { gone: true };
    const { state, by } = await status();
    if (state === "open" && !question.prepared) {
      const early = await prepare(question);
      question.prepared = true;
      if (early) {
        question.answer(early);
        return { gone: true };
      }
    }
    const { kind, options, url, items } = question;
    return { state, by, kind, site: hostOf(url), user: options.userName, items };
  },
  decide: async ({ id, choice }) => {
    const question = questions.get(id);
    if (question) question.answer(await decide(question, choice));
    return {};
  },
  other: async ({ id }) => {
    questions.get(id)?.answer(NATIVE);
    return {};
  },
};

// Locks in time even when nobody asks for anything, and sees whether an agent
// is waiting.
chrome.alarms.create("lock", { periodInMinutes: 1 });
chrome.alarms.onAlarm.addListener(async () => {
  if ((await kind()) !== "server") return;
  const { state } = await status().catch(() => ({}));
  if (state === "open") await server.asks().catch(() => {});
});

chrome.runtime.onInstalled.addListener(async ({ reason }) => {
  if (reason === "install" && !(await kind())) chrome.tabs.create({ url: "setup.html" });
});

chrome.runtime.onMessage.addListener((message, sender, reply) => {
  if (sender.id !== chrome.runtime.id) return false;
  const own = sender.url?.startsWith(OWN);
  const work = (own ? fromOwnWindows : fromPages)[message?.type];
  if (!work) return false;
  safely((async () => work(message, sender))()).then(reply);
  return true;
});
