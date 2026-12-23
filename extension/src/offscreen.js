import { makeRoom } from "./room.js";

const run = makeRoom();
chrome.runtime.onMessage.addListener((message, sender, reply) => {
  const own = sender.id === chrome.runtime.id && !sender.tab;
  if (!own || message?.to !== "offscreen") return false;
  run(message.method, message.args).then(reply);
  return true;
});
