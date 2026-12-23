// What stays on this device, in a place that pages and their scripts cannot
// reach. The vault itself is in there only as the server has it: sealed.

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

export const get = (key) => run("readonly", (all) => all.get(key));
export const put = (key, value) => run("readwrite", (all) => all.put(value, key));
export const clear = () => run("readwrite", (all) => all.clear());
export const remove = (key) => run("readwrite", (all) => all.delete(key));
