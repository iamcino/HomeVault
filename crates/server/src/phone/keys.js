// What the page and its service worker share: the keys of this phone, and how
// it talks to the server. See crates/core/src/phone.rs.

const homeVault = (() => {
  const vi = navigator.language.startsWith("vi");
  const say = (inVi, inEn) => (vi ? inVi : inEn);
  const LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
  const utf8 = new TextEncoder();

  // --- what this phone keeps ------------------------------------------------

  const opened = new Promise((resolve, reject) => {
    const ask = indexedDB.open("home-vault-phone", 1);
    ask.onupgradeneeded = () => ask.result.createObjectStore("kept");
    ask.onsuccess = () => resolve(ask.result);
    ask.onerror = () => reject(ask.error);
  });
  async function kept(how, work) {
    const change = (await opened).transaction("kept", how);
    const ask = work(change.objectStore("kept"));
    return new Promise((resolve, reject) => {
      change.oncomplete = () => resolve(ask.result);
      change.onerror = change.onabort = () => reject(change.error);
    });
  }
  /** The token, and the code as a key that can be used but not read. */
  const own = () => kept("readonly", (store) => store.get("own"));
  const forget = () => kept("readwrite", (store) => store.delete("own"));

  // --- the code ---------------------------------------------------------------

  function bytesOfCode(code) {
    const clean = code.toUpperCase().replace(/[\s-]/g, "").replace(/0/g, "O").replace(/1/g, "I").replace(/8/g, "B");
    if (clean.length !== 32 || [...clean].some((letter) => !LETTERS.includes(letter))) return null;
    const out = new Uint8Array(20);
    let [bits, count, at] = [0, 0, 0];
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
  const part = (info) => ({ name: "HKDF", hash: "SHA-256", salt: utf8.encode("home-vault/phone/v1"), info });
  const secretOf = (bytes) => crypto.subtle.importKey("raw", bytes, "HKDF", false, ["deriveBits", "deriveKey"]);
  const proofOf = async (secret) =>
    new Uint8Array(await crypto.subtle.deriveBits(part(utf8.encode("proof")), secret, 256));

  const bytesOfId = (id) => Uint8Array.from(id.replaceAll("-", "").match(/../g), (two) => parseInt(two, 16));
  const joined = (word, id) => Uint8Array.from([...utf8.encode(word), ...bytesOfId(id)]);
  const keyFor = (secret, agent, extractable = false) =>
    crypto.subtle.deriveKey(part(joined("agent", agent)), secret, { name: "AES-GCM", length: 256 }, extractable, ["encrypt", "decrypt"]);

  const toBase64 = (bytes) => btoa(String.fromCharCode(...bytes));
  const fromBase64 = (words) => Uint8Array.from(atob(words), (letter) => letter.charCodeAt(0));

  async function open(secret, ask) {
    const sealed = fromBase64(ask.sealed);
    const how = { name: "AES-GCM", iv: sealed.slice(0, 12), additionalData: joined("question", ask.id) };
    const plain = await crypto.subtle.decrypt(how, await keyFor(secret, ask.agent), sealed.slice(12));
    return { ...JSON.parse(new TextDecoder().decode(plain)), id: ask.id, by: ask.agent, expires: ask.expires };
  }
  async function seal(secret, question, decision) {
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const how = { name: "AES-GCM", iv, additionalData: joined("answer", question.id) };
    const plain = utf8.encode(JSON.stringify(decision));
    const body = await crypto.subtle.encrypt(how, await keyFor(secret, question.by), plain);
    return toBase64(Uint8Array.from([...iv, ...new Uint8Array(body)]));
  }

  // --- the server -------------------------------------------------------------

  /** Throws the status, or 0 when the server cannot be reached. */
  async function call(method, path, token, body) {
    const answer = await fetch(`/api/phone${path}`, {
      method,
      headers: { ...(token && { authorization: `Bearer ${token}` }), "content-type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    }).catch(() => {
      throw 0;
    });
    if (!answer.ok) throw answer.status;
    return answer.status === 204 ? null : answer.json();
  }

  async function pair(code, name) {
    const bytes = bytesOfCode(code);
    if (!bytes) throw 400;
    const secret = await secretOf(bytes);
    const { token } = await call("POST", "/pair", null, { proof: toBase64(await proofOf(secret)), name });
    await kept("readwrite", (store) => store.put({ token, secret, name }, "own"));
  }

  /** What waits for an answer. One that cannot be read is not for this phone. */
  async function questions(mine) {
    const asks = await call("GET", "/asks", mine.token);
    const read = await Promise.all(asks.map((ask) => open(mine.secret, ask).catch(() => null)));
    return read.filter(Boolean);
  }

  const answer = async (mine, question, decision) =>
    call("POST", `/asks/${question.id}`, mine.token, await seal(mine.secret, question, decision));

  // --- words --------------------------------------------------------------------

  const BRANDS = ["ChatGPT", "DeepSeek", "GitHub", "GPT", "OpenAI", "OpenClaw", "OpenCode"];
  /** As people write it. The server keeps names in small letters. */
  const called = (name) =>
    name.split(/[-_ ]+/).filter(Boolean)
      .map((word) => BRANDS.find((brand) => brand.toLowerCase() === word.toLowerCase()) ?? word[0].toUpperCase() + word.slice(1))
      .join(" ") || name;
  const things = (question) => question.names.join(", ") || say("một mục", "an item");

  return { say, vi, own, forget, bytesOfCode, secretOf, proofOf, keyFor, open, seal, call, pair, questions, answer, called, things };
})();
