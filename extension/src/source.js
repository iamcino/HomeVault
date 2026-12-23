// Where the vault is: on the person's server and opened here, or open in the
// app on this computer.

import * as link from "./link.js";
import * as server from "./server.js";

const { Away } = link;
export { Away, link, server };

/** "server", "app", or null before it is set up. */
export async function kind() {
  if (await server.isSetUp()) return "server";
  return (await link.pairedKeys()) ? "app" : null;
}

export async function status() {
  const by = await kind();
  if (!by) return { state: "unpaired" };
  return { by, state: await (by === "server" ? server : link).state() };
}

export async function ask(call) {
  const by = await kind();
  if (by === "app") return link.ask(call);
  const state = by ? await server.state() : "unpaired";
  if (state !== "open") throw new Away(state);
  return server.ask(call);
}

/** Lets people open the vault. */
export async function show() {
  if ((await kind()) === "app") return link.show();
  const url = chrome.runtime.getURL("popup.html#window");
  await chrome.windows.create({ url, type: "popup", width: 392, height: 420 });
}

export async function forget() {
  if ((await kind()) === "server") return server.logout();
  return link.forget();
}
