// Runs when the phone is woken. The message itself is empty, so this asks the
// server what happened.

importScripts("/phone/keys.js");
const { say, own, questions, called, things } = homeVault;

const PAGE = "/phone";

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (event) => event.waitUntil(clients.claim()));

self.addEventListener("push", (event) => event.waitUntil(tell()));

async function tell() {
  const show = (title, more) => registration.showNotification(title, { icon: "/phone/icon.png", ...more });
  const mine = await own();
  const open = mine ? await questions(mine).catch(() => null) : null;
  // Browsers want to see something for every message.
  if (!open) return show(say("Có agent đang chờ bạn", "An agent is waiting for you"), { tag: "any" });
  if (!open.length) return show(say("Đã có câu trả lời", "It was answered already"), { tag: "any", silent: true });
  const shown = new Set((await registration.getNotifications()).map((one) => one.tag));
  const fresh = open.filter((one) => !shown.has(one.id));
  for (const one of fresh.length ? fresh : open.slice(-1)) {
    const who = called(one.agent);
    await show(say(`${who} muốn dùng ${things(one)}`, `${who} wants to use ${things(one)}`), { body: one.purpose, tag: one.id });
  }
}

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil(
    clients.matchAll({ type: "window" }).then((all) => {
      const page = all.find((one) => new URL(one.url).pathname === PAGE);
      return page ? page.focus() : clients.openWindow(PAGE);
    }),
  );
});
