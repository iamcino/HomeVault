// Runs the vault apart from everything else, because working out the key from
// the master password and waiting for the server take their time.

import start, { Keeper } from "./wasm/vault.js";

const ready = start().then(() => new Keeper());

self.onmessage = async ({ data: { id, method, args } }) => {
  try {
    const keeper = await ready;
    const result = keeper[method](...args);
    // Between the parts of an extension only plain lists arrive as they were.
    postMessage({ id, result: result instanceof Uint8Array ? [...result] : result });
  } catch (why) {
    let error;
    try {
      error = JSON.parse(why.message);
    } catch {
      error = { kind: "other", message: String(why?.message ?? why) };
    }
    postMessage({ id, error });
  }
};
