// Paints the town apart from the page, so that the page never waits for it.

import start, * as town from "./wasm/town.js";

const ready = start();

self.onmessage = async ({ data: { id, method, args } }) => {
  await ready;
  try {
    const made = town[method](...args);
    if (!(made instanceof town.Painted)) return postMessage({ id, made });
    const { width, height } = made;
    const picture = await createImageBitmap(new ImageData(new Uint8ClampedArray(made.pixels()), width, height));
    postMessage({ id, made: picture }, [picture]);
  } catch (why) {
    postMessage({ id, failed: String(why?.message ?? why) });
  }
};
