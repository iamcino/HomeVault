// The vault of people who have a server: opened right here, without the app.

import { makeRoom } from "./room.js";
import * as store from "./store.js";

/** The server has something new for us at the latest after this. */
const FRESH = 60 * 1000;
export const LOCK_AFTER = 15;

export class Trouble extends Error {
  constructor({ kind, message }) {
    super(message);
    this.kind = kind;
  }
}

let room = null;
async function send(method, args) {
  if (!chrome.offscreen) {
    room ??= makeRoom();
    return room(method, args);
  }
  if (!(await chrome.offscreen.hasDocument())) {
    room ??= chrome.offscreen
      .createDocument({
        url: "offscreen.html",
        reasons: ["WORKERS"],
        justification: "Opens the vault and reads it apart from the browser's own work.",
      })
      .finally(() => (room = null));
    await room;
  }
  return chrome.runtime.sendMessage({ to: "offscreen", method, args });
}

async function run(method, ...args) {
  const { result, error } = await send(method, args);
  if (error) throw new Trouble(error);
  return result;
}

const toBase64 = (bytes) => btoa(String.fromCharCode(...bytes));
const fromBase64 = (words) => Uint8Array.from(atob(words), (letter) => letter.charCodeAt(0));

export const settings = async () => ({
  lockAfter: LOCK_AFTER,
  stay: false,
  checkLeaks: false,
  ...(await store.get("settings")),
});

export const isSetUp = async () => !!(await store.get("session"));

// The key of the open vault is only in memory, where it survives when the
// browser puts the extension to rest, and is gone when the browser ends. Only
// people who want to stay unlocked have it on the disk, sealed with a key that
// the browser does not give out.

const CONTEXT = { name: "AES-GCM", iv: new Uint8Array(12) };

async function keep(key) {
  await chrome.storage.session.set({ key: toBase64(key), used: Date.now() });
  if (!(await settings()).stay) return store.remove("stay");
  // Each key seals once, so the fixed number above never repeats with it.
  const use = await crypto.subtle.generateKey({ name: "AES-GCM", length: 256 }, false, ["encrypt", "decrypt"]);
  await store.put("stay", { use, sealed: await crypto.subtle.encrypt(CONTEXT, use, Uint8Array.from(key)) });
}

async function keptKey() {
  const { key, used } = await chrome.storage.session.get(["key", "used"]);
  const { stay, lockAfter } = await settings();
  if (key) {
    if (!stay && lockAfter && Date.now() - used > lockAfter * 60 * 1000) return null;
    return [...fromBase64(key)];
  }
  const kept = stay && (await store.get("stay"));
  if (!kept) return null;
  const opened = new Uint8Array(await crypto.subtle.decrypt(CONTEXT, kept.use, kept.sealed));
  await chrome.storage.session.set({ key: toBase64(opened), used: Date.now() });
  return [...opened];
}

let fetched = 0;
let fetching = null;

/** Gets the items from the server. Without it, those from last time stay. */
function refresh() {
  fetching ??= (async () => {
    try {
      await store.put("items", await run("fetch"));
      fetched = Date.now();
      checkLeaks();
    } catch (why) {
      // Another device logged this one out.
      if (why.kind === "logged_out") await forgetHere();
      throw why;
    } finally {
      fetching = null;
    }
  })();
  return fetching;
}

// --- passwords that were stolen somewhere ---------------------------------------

const LEAKS = "https://api.pwnedpasswords.com";
const LEAKS_AGAIN = 10 * 60 * 1000;
let checking = null;
let noLeaksUntil = 0;

const recallLeaks = async () => run("set_leaks", (await store.get("leaks")) ?? null);

/** Asks about each password once a week, a few signs of its print at a time.
    Nothing is asked before the person turns it on. */
export function checkLeaks() {
  checking ??= (async () => {
    let left = 1;
    try {
      while (left && (await settings()).checkLeaks && Date.now() > noLeaksUntil) {
        left = await run("check_leaks", LEAKS);
        if (!left || left % 20 === 0) await store.put("leaks", await run("leaks"));
      }
    } catch {
      noLeaksUntil = Date.now() + LEAKS_AGAIN;
    } finally {
      checking = null;
    }
    return { left };
  })();
  return checking;
}

/** Gives how many are left to ask about, which is 0 when all went well. */
export async function setLeaks(on) {
  await change({ checkLeaks: on });
  noLeaksUntil = 0;
  if (on) return checkLeaks();
  await store.remove("leaks");
  await run("set_leaks", null);
  return { left: 0 };
}

// --- what was used here -----------------------------------------------------------

/** By item: how often, and when last, in seconds. For the lights of the town. */
export async function uses() {
  const sealed = await store.get("uses");
  return sealed ? JSON.parse(await run("unseal", "uses", sealed).catch(() => "{}")) : {};
}

async function used(id) {
  const all = await uses();
  const [times = 0] = all[id] ?? [];
  all[id] = [times + 1, Math.floor(Date.now() / 1000)];
  await store.put("uses", await run("seal", "uses", JSON.stringify(all)));
}

/** Work after which the vault is open. Any page may ask meanwhile how things
    are, and that must not lock what is just being opened. */
let unlocking = 0;
let unlocks = 0;
const unlocksBy = (work) => async (...args) => {
  unlocking++;
  unlocks++;
  try {
    await opening?.catch(() => {});
    return await work(...args);
  } finally {
    unlocking--;
    // What was asked before this does not know of it.
    opening = null;
  }
};

/** Opens the vault again when it should be open. */
let opening = null;
export function state() {
  opening ??= reopen().finally(() => (opening = null));
  return opening;
}

async function reopen() {
  const session = await store.get("session");
  if (!session) return "unpaired";
  const before = unlocks;
  const key = await keptKey();
  if (!key) {
    if (!unlocking && before === unlocks) await lock();
    return "locked";
  }
  if (await run("is_open")) return "open";
  await run("set_session", session);
  await run("unlock_with_key", key);
  await recallLeaks();
  const items = await store.get("items");
  if (items) await run("load", items);
  const news = refresh();
  if (items) news.catch(() => {});
  else await news;
  return "open";
}

async function opened() {
  await store.put("session", await run("session"));
  if (globalThis.homeVaultStore?.()) await run("make_brief");
  await keep(await run("key"));
  await recallLeaks();
  fetched = 0;
  const items = await store.get("items");
  if (items) await run("load", items).catch(() => store.remove("items"));
  await refresh().catch((why) => {
    if (!items) throw why;
  });
}

export const login = unlocksBy(async ({ server, name, password, device }) => {
  await run("login", server, name, password, device);
  return loggedIn();
});

export const startPasskey = (server) => run("start_passkey", server);

/** With nothing but a passkey, which opens the vault too. */
export const loginPasskey = unlocksBy(async ({ server, challenge, signed, secret, device }) => {
  await run("login_passkey", server, challenge, JSON.stringify(signed), secret, device);
  return loggedIn();
});

/** Opens the vault, or gives the ways to do the second step. */
async function loggedIn() {
  const half = await run("waiting");
  if (half) return { state: "second", half: JSON.parse(half) };
  await store.remove("items");
  await opened();
  return { state: "open" };
}

export const sendLoginCode = (half) => run("send_login_code", JSON.stringify(half));

export const finishLogin = unlocksBy(async ({ half, password, proof }) => {
  await run("finish_login", JSON.stringify(half), password, JSON.stringify(proof));
  return loggedIn();
});

/** Two-step login, for the extension's own page. */
export const second = async () => JSON.parse(await run("second"));
export const newTotp = async () => JSON.parse(await run("new_totp"));
export const changeSecond = async (password, change) =>
  JSON.parse(await run("change_second", password, JSON.stringify(change)));

export const addPasskey = async (password, made, secret) =>
  JSON.parse(await run("add_passkey", password, JSON.stringify(made), secret));

/** The whole vault as the text of a file for other apps. */
export const exported = (password, table) => run("export", password, table);

export const register = unlocksBy(async ({ server, invite, name, password, device }) => {
  const recovery = await run("register", server, invite, name, password, device);
  // The account is there from here on, so the code must come out.
  await store.remove("items");
  await opened().catch(() => {});
  return { recovery };
});

/** Has the server mail a code for setting a new master password. */
export const askReset = ({ server, name }) => run("ask_reset", server, name);

export const recover = unlocksBy(async ({ server, reset, code, password, device }) => {
  const recovery = await run("recover", server, reset, code, password, device);
  // From here on the new code must come out, and what was here is of no use.
  const half = await run("waiting");
  if (half) {
    await forgetHere();
    return { recovery, half: JSON.parse(half) };
  }
  if (await run("session")) {
    await store.remove("items");
    await opened().catch(() => {});
  } else {
    await forgetHere();
  }
  return { recovery };
});

export const unlock = unlocksBy(async (password) => {
  const session = await store.get("session");
  await run("set_session", session);
  await run("unlock", password);
  await opened();
});

/** Those that open the locked vault. */
export async function passkeysHere() {
  await run("set_session", await store.get("session"));
  const { second, site } = JSON.parse(await run("second"));
  return { site, known: site ? second.passkeys.filter((key) => key.vault_key) : [] };
}

export const unlockWithPasskey = unlocksBy(async (id, secret) => {
  await run("set_session", await store.get("session"));
  await run("unlock_with_passkey", id, secret);
  await opened();
});

export async function lock() {
  await chrome.storage.session.remove(["key", "used"]);
  await chrome.action.setBadgeText({ text: "" });
  await store.remove("stay");
  await run("lock");
}

export async function change(wanted) {
  await store.put("settings", { ...(await settings()), ...wanted });
  if (await run("is_open")) await keep(await run("key"));
}

async function forgetHere() {
  await chrome.action.setBadgeText({ text: "" });
  await chrome.storage.session.remove(["key", "used"]);
  await store.clear();
  await run("lock");
}

export async function logout() {
  const session = await store.get("session");
  if (session) await run("set_session", session);
  await run("logout");
  await forgetHere();
}

/** For the extension's own page, which may see and change everything. */
export async function manage(call) {
  const { answer, changed } = JSON.parse(await run("manage", JSON.stringify(call)));
  await chrome.storage.session.set({ used: Date.now() });
  if (changed) await refresh();
  if (call.call === "value" && call.uses) await used(call.id).catch(() => {});
  return answer;
}

/** What agents wait for. Looking by itself does not keep the vault open. */
export async function asks() {
  const { asks } = JSON.parse(await run("manage", JSON.stringify({ call: "asks" }))).answer;
  await chrome.action.setBadgeText({ text: asks.length ? `${asks.length}` : "" });
  return { asks };
}

export async function answer(password, id, reply) {
  if (await run("answer", password, id, JSON.stringify(reply))) await refresh();
  await chrome.storage.session.set({ used: Date.now() });
  await asks().catch(() => {});
}

export async function changePassword(old, password) {
  await run("change_password", old, password);
  await store.put("session", await run("session"));
}

export const devices = async () => ({ devices: JSON.parse(await run("devices")) });
export const logOutDevice = (id) => run("log_out_device", id);

/** Whose vault it is. */
export async function account() {
  const { server, name } = JSON.parse(await store.get("session"));
  return { server, name };
}

export async function ask(call) {
  const { answer, changed, in_use, copy } = JSON.parse(await run("ask", JSON.stringify(call)));
  if (in_use) await chrome.storage.session.set({ used: Date.now() });
  if (call.id && ["copy", "fill"].includes(call.call)) await used(call.id).catch(() => {});
  if (changed) await refresh().catch(() => {});
  else if (Date.now() - fetched > FRESH) refresh().catch(() => {});
  return copy == null ? answer : { ...answer, copy };
}
