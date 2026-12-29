// Talks to the app. The browser starts a small program that passes messages
// on, and everything secret is sealed with keys that only this extension and
// the app have. See crates/core/src/link.rs.

import * as store from "./store.js";

const HOST = "pw.cino.home_vault";
const LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const text = new TextEncoder();

/** Why something could not be asked: "unpaired", "missing", "closed", "locked" or "unknown". */
export class Away extends Error {
  constructor(state) {
    super(state);
    this.state = state;
  }
}

export function bytesOfCode(code) {
  const clean = code.toUpperCase().replace(/[\s-]/g, "").replace(/0/g, "O").replace(/1/g, "I").replace(/8/g, "B");
  if (clean.length !== 32 || [...clean].some((letter) => !LETTERS.includes(letter))) return null;
  const out = new Uint8Array(20);
  let bits = 0;
  let count = 0;
  let at = 0;
  for (const letter of clean) {
    bits = (bits << 5) | LETTERS.indexOf(letter);
    count += 5;
    if (count >= 8) {
      count -= 8;
      out[at++] = (bits >> count) & 0xff;
    }
  }
  return out;
}

export async function keysOfCode(bytes, extractable = false) {
  const code = await crypto.subtle.importKey("raw", bytes, "HKDF", false, ["deriveBits", "deriveKey"]);
  const how = (info) => ({
    name: "HKDF",
    hash: "SHA-256",
    salt: text.encode("home-vault/browser/v1"),
    info: text.encode(info),
  });
  const key = (info, use) =>
    crypto.subtle.deriveKey(how(info), code, { name: "AES-GCM", length: 256 }, extractable, [use]);
  const id = new Uint8Array(await crypto.subtle.deriveBits(how("id"), code, 64));
  return {
    id: [...id].map((byte) => byte.toString(16).padStart(2, "0")).join(""),
    toApp: await key("to app", "encrypt"),
    toBrowser: await key("to browser", "decrypt"),
  };
}

const toBase64 = (bytes) => btoa(String.fromCharCode(...bytes));
const fromBase64 = (words) => Uint8Array.from(atob(words), (letter) => letter.charCodeAt(0));

let keys;
export async function pairedKeys() {
  keys ??= (await store.get("app")) ?? null;
  return keys;
}

export async function forget() {
  keys = null;
  await store.remove("app");
}

let port = null;
let greeting = null;
let number = 0;
let waiting = [];
let missing = false;

function connect() {
  greeting = null;
  number = 0;
  missing = false;
  port = chrome.runtime.connectNative(HOST);
  port.onMessage.addListener((message) => {
    if (message.greeting) {
      greeting = fromBase64(message.greeting);
      number = 0;
      return;
    }
    if (message.state === "closed") greeting = null;
    waiting.shift()?.(message);
  });
  port.onDisconnect.addListener(() => {
    // Reading it tells the browser that the failure was seen.
    void chrome.runtime.lastError;
    missing = true;
    port = null;
    greeting = null;
    for (const answer of waiting.splice(0)) answer({ state: "missing" });
  });
}

function send(message) {
  if (!port) connect();
  return new Promise((resolve) => {
    waiting.push(resolve);
    port.postMessage(message);
  });
}

// One question at a time, because their numbers have to go up.
let line = Promise.resolve();
function inTurn(work) {
  const next = line.then(work, work);
  line = next.catch(() => {});
  return next;
}

/** "open", "locked", "closed" (the app does not run) or "missing" (not set up). */
export const state = () =>
  inTurn(async () => {
    const answer = await send({ ask: "state" });
    if (answer.material !== undefined) await follow(answer.material);
    return answer.state;
  });

/** Wears what the app wears. Its number for Classic is far from the materials. */
async function follow(number) {
  const material = number === 9 ? "classic" : ["porcelain", "glass", "paper", "ink", "wool", "lacquer"][number];
  const known = await chrome.storage.local.get("material");
  if (material && known.material !== material) await chrome.storage.local.set({ material });
}

/** Brings the app's window up, and starts the app when needed. */
export const show = () => inTurn(async () => (await send({ ask: "show" })).state);

function bind(count) {
  const bytes = new Uint8Array(24);
  bytes.set(greeting);
  new DataView(bytes.buffer).setBigUint64(16, BigInt(count));
  return bytes;
}

async function askOnce(call, use) {
  if (!greeting) {
    const now = (await send({ ask: "state" })).state;
    if (now !== "open") throw new Away(now);
  }
  const count = ++number;
  const nonce = crypto.getRandomValues(new Uint8Array(12));
  const about = bind(count);
  const plain = text.encode(JSON.stringify(call));
  const how = { name: "AES-GCM", iv: nonce, additionalData: about };
  const sealed = new Uint8Array(await crypto.subtle.encrypt(how, use.toApp, plain));
  const box = new Uint8Array(12 + sealed.length);
  box.set(nonce);
  box.set(sealed, 12);
  const answer = await send({ id: use.id, n: count, box: toBase64(box) });
  if (answer.state) throw new Away(answer.state);
  if (answer.error) throw new Away(answer.error);
  const back = fromBase64(answer.box);
  const opened = await crypto.subtle.decrypt(
    { name: "AES-GCM", iv: back.slice(0, 12), additionalData: about },
    use.toBrowser,
    back.slice(12),
  );
  const result = JSON.parse(new TextDecoder().decode(opened));
  if (result.failed) throw new Error(result.failed);
  return result;
}

/** Asks the open vault. Throws `Away` when there is none to ask. */
export async function ask(call) {
  const use = await pairedKeys();
  if (!use) throw new Away("unpaired");
  return inTurn(async () => {
    try {
      return await askOnce(call, use);
    } catch (why) {
      // The app was started again since the last question.
      if (!(why instanceof Away) || !["closed", "unreadable"].includes(why.state)) throw why;
      greeting = null;
      return askOnce(call, use);
    }
  });
}

export async function pair(code, browser) {
  const bytes = bytesOfCode(code);
  if (!bytes) throw new Away("unknown");
  const use = await keysOfCode(bytes);
  await inTurn(() => {
    greeting = null;
    return askOnce({ call: "hello", browser }, use);
  });
  // The keys cannot be read out of there, only used.
  await store.put("app", use);
  keys = use;
}
