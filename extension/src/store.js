// What stays on this device, in a place that pages and their scripts cannot
// reach. The vault itself is in there only as the server has it: sealed.

/** The pages of a server may have a place of their own, see web/browser.js. */
const own = globalThis.homeVaultStore;

function run(mode, work) {
  return new Promise((resolve, reject) => {
    const opening = indexedDB.open("home-vault", 1);
    opening.onupgradeneeded = () => opening.result.createObjectStore("kept");
    opening.onerror = () => reject(opening.error);
    opening.onsuccess = () => {
      const db = opening.result;
      const change = db.transaction("kept", mode);
      const asked = work(change.objectStore("kept"));
      change.oncomplete = () => {
        db.close();
        resolve(asked.result);
      };
      change.onabort = change.onerror = () => {
        db.close();
        reject(change.error);
      };
    };
  });
}

const disk = {
  get: (key) => run("readonly", (all) => all.get(key)),
  put: (key, value) => run("readwrite", (all) => all.put(value, key)),
  clear: () => run("readwrite", (all) => all.clear()),
  remove: (key) => run("readwrite", (all) => all.delete(key)),
};
const place = () => own?.() ?? disk;

export const get = async (key) => place().get(key);
export const put = async (key, value) => place().put(key, value);
export const remove = async (key) => place().remove(key);
export async function clear() {
  await place().clear();
  // Also what is left from when this browser was remembered.
  if (place() !== disk) await disk.clear();
}
