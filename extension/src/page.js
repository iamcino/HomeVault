// Runs among the page's own scripts, so that the page finds Home Vault when it
// asks the browser for a passkey. Nothing here is trusted by the rest: a page
// could say the same things by itself.

(() => {
  const container = globalThis.CredentialsContainer?.prototype;
  if (!container || !globalThis.PublicKeyCredential || !isSecureContext) return;
  const native = { create: container.create, get: container.get };
  const { addEventListener, postMessage } = window;
  const waiting = new Map();
  let last = 0;

  const toText = (from) => {
    const bytes = ArrayBuffer.isView(from)
      ? new Uint8Array(from.buffer, from.byteOffset, from.byteLength)
      : new Uint8Array(from);
    let words = "";
    for (const byte of bytes) words += String.fromCharCode(byte);
    return btoa(words).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  };
  const toBytes = (words) =>
    Uint8Array.from(atob(words.replace(/-/g, "+").replace(/_/g, "/")), (one) => one.charCodeAt(0)).buffer;

  addEventListener.call(window, "message", (event) => {
    const message = event.data?.homeVaultAnswer;
    if (event.source !== window || !message) return;
    event.stopImmediatePropagation();
    waiting.get(message.token)?.(message.result);
    waiting.delete(message.token);
  }, true);

  const tell = (message) => postMessage.call(window, { homeVault: message }, location.origin);

  /** Asks the extension, which may take as long as people need. */
  function ask(message, signal) {
    const token = `${++last}`;
    return new Promise((resolve, reject) => {
      signal?.throwIfAborted();
      signal?.addEventListener("abort", () => {
        waiting.delete(token);
        tell({ type: "abort", token });
        reject(signal.reason);
      });
      waiting.set(token, resolve);
      tell({ ...message, token });
    });
  }

  /** The page of our own server, where a passkey lets people into the vault. */
  const isOff = () => document.documentElement.dataset.homeVault === "off";

  const paired = ask({ type: "paired" }).then((answer) => !!answer?.paired, () => false);

  /** Looks like what the browser gives. */
  function credential(id, response, kind, results) {
    const own = (value) => ({ value, enumerable: true });
    const parts = { clientDataJSON: own(toBytes(response.client_data)) };
    const json = { clientDataJSON: response.client_data, authenticatorData: response.authenticator_data };
    if (kind === "create") {
      const publicKey = toBytes(response.public_key);
      const data = toBytes(response.authenticator_data);
      Object.assign(parts, {
        attestationObject: own(toBytes(response.attestation_object)),
        getTransports: { value: () => ["internal"] },
        getAuthenticatorData: { value: () => data },
        getPublicKey: { value: () => publicKey },
        getPublicKeyAlgorithm: { value: () => -7 },
      });
      Object.assign(json, {
        attestationObject: response.attestation_object,
        publicKey: response.public_key,
        publicKeyAlgorithm: -7,
        transports: ["internal"],
      });
    } else {
      Object.assign(parts, {
        authenticatorData: own(toBytes(response.authenticator_data)),
        signature: own(toBytes(response.signature)),
        userHandle: own(toBytes(response.user_id)),
      });
      Object.assign(json, { signature: response.signature, userHandle: response.user_id });
    }
    const shape = kind === "create" ? AuthenticatorAttestationResponse : AuthenticatorAssertionResponse;
    return Object.create(PublicKeyCredential.prototype, {
      id: own(id),
      rawId: own(toBytes(id)),
      type: own("public-key"),
      authenticatorAttachment: own("platform"),
      response: own(Object.create(shape.prototype, parts)),
      getClientExtensionResults: { value: () => results },
      toJSON: {
        value: () => ({
          id,
          rawId: id,
          type: "public-key",
          authenticatorAttachment: "platform",
          response: json,
          clientExtensionResults: results,
        }),
      },
    });
  }

  function finish(answer, kind, results) {
    if (answer?.done) return credential(answer.done.id, answer.done, kind, results);
    const { name = "NotAllowedError", message = "It did not work." } = answer?.error ?? {};
    throw new DOMException(message, name);
  }

  const ids = (list) => [...(list ?? [])].filter((one) => one.type === "public-key").map((one) => toText(one.id));

  async function create(options) {
    const asked = options?.publicKey;
    const goNative = () => native.create.call(this, options);
    if (!asked || isOff() || asked.authenticatorSelection?.authenticatorAttachment === "cross-platform") return goNative();
    // It is about accounts that have no passkey yet, without asking anyone.
    if (options.mediation === "conditional" || !(await paired)) return goNative();
    let message;
    try {
      const algorithms = [...(asked.pubKeyCredParams ?? [])].map((one) => one.alg);
      message = {
        type: "passkey",
        kind: "create",
        options: {
          rpId: `${asked.rp.id ?? location.hostname}`,
          rpName: `${asked.rp.name ?? ""}`,
          userId: toText(asked.user.id),
          userName: `${asked.user.name || asked.user.displayName || ""}`,
          challenge: toText(asked.challenge),
          algorithms: algorithms.length ? algorithms : [-7],
          exclude: ids(asked.excludeCredentials),
        },
      };
    } catch {
      // The browser says best what is wrong with it.
      return goNative();
    }
    const answer = await ask(message, options.signal);
    if (!answer || answer.native) return goNative();
    return finish(answer, "create", asked.extensions?.credProps ? { credProps: { rk: true } } : {});
  }

  async function get(options) {
    const asked = options?.publicKey;
    const goNative = (changed = options) => native.get.call(this, changed);
    if (!asked || isOff() || !(await paired)) return goNative();
    let wanted;
    try {
      wanted = {
        rpId: `${asked.rpId ?? location.hostname}`,
        challenge: toText(asked.challenge),
        allow: ids(asked.allowCredentials),
      };
    } catch {
      return goNative();
    }
    if (options.mediation !== "conditional") {
      const answer = await ask({ type: "passkey", kind: "get", options: wanted }, options.signal);
      return !answer || answer.native ? goNative() : finish(answer, "get", {});
    }
    // Both lists are there, and whichever people choose from counts.
    const stop = new AbortController();
    const signals = [stop.signal, options.signal].filter(Boolean);
    const ours = ask({ type: "conditional", options: wanted }, options.signal).then((answer) => {
      const found = finish(answer, "get", {});
      stop.abort();
      return found;
    });
    const can = await nativeConditional?.call(PublicKeyCredential).catch(() => false);
    if (!can) return ours;
    const theirs = goNative({ ...options, signal: AbortSignal.any(signals) }).catch((why) => {
      // It ended because people chose from our list.
      if (stop.signal.aborted) return ours;
      throw why;
    });
    return Promise.race([ours, theirs]);
  }

  const nativeConditional = PublicKeyCredential.isConditionalMediationAvailable;
  const nativePlatform = PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable;
  const replace = (on, name, value) =>
    Object.defineProperty(on, name, { value, configurable: true, writable: true, enumerable: true });
  replace(container, "create", function (options) { return create.call(this, options); });
  replace(container, "get", function (options) { return get.call(this, options); });
  replace(PublicKeyCredential, "isConditionalMediationAvailable", async () =>
    (!isOff() && (await paired)) || !!(await nativeConditional?.call(PublicKeyCredential)));
  replace(PublicKeyCredential, "isUserVerifyingPlatformAuthenticatorAvailable", async () =>
    (!isOff() && (await paired)) || !!(await nativePlatform?.call(PublicKeyCredential)));
})();
