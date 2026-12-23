// Keeps the worker with the vault. In Firefox the background page can do that
// by itself. In Chromium it takes a page of its own that nobody sees.

export function makeRoom() {
  const worker = new Worker(new URL("worker.js", import.meta.url), { type: "module" });
  const waiting = new Map();
  let last = 0;
  worker.onmessage = ({ data }) => {
    waiting.get(data.id)?.(data);
    waiting.delete(data.id);
  };
  return (method, args) =>
    new Promise((resolve) => {
      const id = ++last;
      waiting.set(id, resolve);
      worker.postMessage({ id, method, args });
    });
}
