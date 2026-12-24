// Where the desktop app sends people for a passkey, because browsers can ask
// for one on every system. What comes of it goes back to the app on the same
// computer, and to nobody else. The part after # never reaches the server.

(() => {
  const vi = navigator.language.startsWith("vi");
  const say = (inVi, inEn) => (vi ? inVi : inEn);
  const wish = new URLSearchParams(location.hash.slice(1));
  const [title, hint] = [document.querySelector("h1"), document.querySelector("p")];
  const [button, why] = [document.querySelector("button"), document.querySelector("[role=alert]")];
  document.documentElement.lang = vi ? "vi" : "en";
  // The passkey must not end up in the vault that it lets people into.
  document.documentElement.dataset.homeVault = "off";

  const toText = (from) => {
    let words = "";
    for (const byte of new Uint8Array(from)) words += String.fromCharCode(byte);
    return btoa(words).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  };
  const toBytes = (words) =>
    Uint8Array.from(atob(words.replace(/-/g, "+").replace(/_/g, "/")), (one) => one.charCodeAt(0));

  const making = wish.get("make") === "1";
  const port = Number(wish.get("port"));
  title.textContent = making ? say("Tạo passkey", "Create a passkey") : say("Đăng nhập Home Vault", "Log in to Home Vault");
  hint.textContent = say("Yêu cầu này đến từ app Home Vault trên máy này. Không phải bạn thì hãy đóng trang.", "The Home Vault app on this computer asked for this. If that was not you, close this page.");
  button.textContent = say("Tiếp tục với passkey", "Go on with a passkey");
  if (!Number.isInteger(port) || port < 1 || port > 65535 || !wish.get("state")) {
    hint.textContent = say("Hãy mở trang này từ app Home Vault.", "Open this page from the Home Vault app.");
    button.remove();
    return;
  }

  async function make() {
    const name = wish.get("name") ?? "";
    const { id, response } = await navigator.credentials.create({
      publicKey: {
        challenge: crypto.getRandomValues(new Uint8Array(32)),
        rp: { id: location.hostname, name: "Home Vault" },
        user: { id: toBytes(wish.get("user")), name, displayName: name },
        pubKeyCredParams: [{ type: "public-key", alg: -7 }, { type: "public-key", alg: -257 }],
        excludeCredentials: ids(),
        authenticatorSelection: { residentKey: "discouraged", userVerification: "preferred" },
      },
    });
    return { id, rp_id: location.hostname, key: toText(response.getPublicKey()) };
  }

  async function use() {
    const { id, response } = await navigator.credentials.get({
      publicKey: {
        challenge: toBytes(wish.get("challenge")),
        rpId: location.hostname,
        allowCredentials: ids(),
        userVerification: "preferred",
      },
    });
    return {
      id,
      client_data: toText(response.clientDataJSON),
      authenticator_data: toText(response.authenticatorData),
      signature: toText(response.signature),
    };
  }

  const ids = () => wish.getAll("id").map((id) => ({ type: "public-key", id: toBytes(id) }));

  button.addEventListener("click", async () => {
    button.disabled = true;
    why.textContent = "";
    try {
      const answer = toText(new TextEncoder().encode(JSON.stringify(await (making ? make() : use()))));
      location.replace(`http://127.0.0.1:${port}/?${new URLSearchParams({ state: wish.get("state"), code: answer })}`);
    } catch (error) {
      why.textContent =
        error.name === "InvalidStateError"
          ? say("Thiết bị này đã có passkey cho tài khoản.", "This device has a passkey for the account already.")
          : say("Chưa xong. Bạn có thể thử lại.", "That did not work. You can try again.");
    }
    button.disabled = false;
  });
  button.focus();
})();
