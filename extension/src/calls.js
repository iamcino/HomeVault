// What the windows for people ask of the vault on the server. The extension and
// the pages of the server share it.

import { Away, server, status } from "./source.js";

/** Failures as data, because errors do not pass between parts of an extension. */
export async function safely(work) {
  try {
    return await work;
  } catch (why) {
    return why instanceof Away ? { state: why.state } : { failed: why.message, kind: why.kind };
  }
}

async function needOpen() {
  const { by, state } = await status();
  if (by !== "server" || state !== "open") throw new Away(state);
}

/** `deviceName` says what this browser is called in the list of devices. */
export const calls = (deviceName) => ({
  status,
  login: async ({ values }) => {
    return server.login({ ...values, device: await deviceName() });
  },
  "start-passkey": async ({ server: at }) => ({ challenge: await server.startPasskey(at) }),
  "login-passkey": async ({ values }) => server.loginPasskey({ ...values, device: await deviceName() }),
  "send-login-code": async ({ half }) => {
    await server.sendLoginCode(half);
    return {};
  },
  "finish-login": (values) => server.finishLogin(values),
  register: async ({ values }) => server.register({ ...values, device: await deviceName() }),
  "ask-reset": async ({ values }) => {
    await server.askReset(values);
    return {};
  },
  recover: async ({ values }) => server.recover({ ...values, device: await deviceName() }),
  unlock: async ({ password }) => {
    await server.unlock(password);
    return { state: "open" };
  },
  "passkeys-here": async () => server.passkeysHere(),
  "unlock-passkey": async ({ id, secret }) => {
    await server.unlockWithPasskey(id, secret);
    return { state: "open" };
  },
  lock: async () => {
    await server.lock();
    return {};
  },
  manage: async ({ ask: call }) => {
    await needOpen();
    return server.manage(call);
  },
  second: async () => {
    await needOpen();
    return server.second();
  },
  "new-totp": async () => {
    await needOpen();
    return server.newTotp();
  },
  "change-second": async ({ password, change }) => {
    await needOpen();
    return server.changeSecond(password, change);
  },
  "add-passkey": async ({ password, made, secret }) => {
    await needOpen();
    return server.addPasskey(password, made, secret);
  },
  asks: async () => {
    await needOpen();
    return server.asks();
  },
  answer: async ({ password, id, reply }) => {
    await needOpen();
    await server.answer(password, id, reply);
    return {};
  },
  uses: async () => {
    await needOpen();
    return { uses: await server.uses() };
  },
  "check-leaks": async ({ on }) => {
    await needOpen();
    return server.setLeaks(on);
  },
  "change-password": async ({ old, password }) => {
    await needOpen();
    await server.changePassword(old, password);
    return {};
  },
  devices: async () => {
    await needOpen();
    return server.devices();
  },
  "log-out-device": async ({ id }) => {
    await needOpen();
    await server.logOutDevice(id);
    return {};
  },
  export: async ({ password, table }) => {
    await needOpen();
    return { file: await server.exported(password, table) };
  },
  logout: async () => {
    await server.logout();
    return {};
  },
  account: () => server.account(),
  settings: () => server.settings(),
  change: async ({ wanted }) => {
    await server.change(wanted);
    return {};
  },
});
