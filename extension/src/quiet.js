// Websites where people do not want to be asked about saving a login. What is
// kept is a print of each name, so that nobody reads here where they have been.

import * as store from "./store.js";

async function print(host, salt) {
  const words = new TextEncoder().encode(`${salt} ${host}`);
  const bytes = new Uint8Array(await crypto.subtle.digest("SHA-256", words));
  return btoa(String.fromCharCode(...bytes));
}

const known = async () => (await store.get("quiet")) ?? { salt: crypto.randomUUID(), sites: [] };

export async function isQuiet(host) {
  const { salt, sites } = await known();
  return sites.includes(await print(host, salt));
}

export async function setQuiet(host, on) {
  const { salt, sites } = await known();
  const site = await print(host, salt);
  const others = sites.filter((one) => one !== site);
  await store.put("quiet", { salt, sites: on ? [...others, site] : others });
}
