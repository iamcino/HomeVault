// The page that answers agents from a phone. It never sees a password: it only
// says yes or no.

(() => {
  const { say, vi, own, forget, bytesOfCode, call, pair, questions, answer, called, things } = homeVault;
  const main = document.querySelector("main");
  const said = document.querySelector("#said");
  document.documentElement.lang = vi ? "vi" : "en";
  // Our own extension has nothing to fill in here.
  document.documentElement.dataset.homeVault = "off";

  const installed = matchMedia("(display-mode: standalone)").matches || navigator.standalone === true;
  // There, only an app on the home screen can be woken, and it keeps its things
  // apart from Safari.
  const isApple = /iPhone|iPad/.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);

  function make(kind, props = {}, ...inside) {
    const element = Object.assign(document.createElement(kind), props);
    element.append(...inside.filter((one) => one !== null));
    return element;
  }
  let quiet;
  function tell(words) {
    said.textContent = words;
    clearTimeout(quiet);
    quiet = setTimeout(() => (said.textContent = ""), 4000);
  }
  const why = (status) =>
    status === 0 ? say("Chưa kết nối được máy chủ", "The server cannot be reached")
      : status === 404 ? say("Đã có câu trả lời, hoặc agent không chờ nữa", "It was answered already, or the agent waits no longer")
      : status === 400 ? say("Mã đã dùng hoặc hết hạn. Hãy tạo mã mới", "The code was used or ran out. Make a new one")
      : say("Chưa làm được. Hãy thử lại", "That did not work. Try again");

  /** Runs something that can fail, with its button held down meanwhile. */
  const doing = (button, work) => async (event) => {
    event?.preventDefault();
    button.disabled = true;
    try {
      await work();
    } catch (status) {
      if (typeof status !== "number") console.error(status);
      tell(why(status));
    }
    button.disabled = false;
  };

  function house(state) {
    const dark = matchMedia("(prefers-color-scheme: dark)").matches;
    return make("img", { className: "house", alt: "", src: `/phone/${state}-${dark ? "dark" : "light"}.png` });
  }

  // --- before it is paired ------------------------------------------------------

  function welcome(code, here = installed || !isApple) {
    if (code && !here) return firstToHomeScreen(code);
    const name = make("input", { value: isApple ? "iPhone" : /Android/.test(navigator.userAgent) ? "Android" : "", required: true, maxLength: 40, autocomplete: "off" });
    const typed = code ? null : make("input", { required: true, autocomplete: "off", autocapitalize: "characters", spellcheck: false });
    const go = make("button", { className: "main", textContent: say("Ghép điện thoại này", "Pair this phone") });
    const form = make("form", { className: "card" },
      typed && make("label", {}, say("Mã ghép", "Pairing code"), typed),
      make("label", {}, say("Tên điện thoại", "Name of this phone"), name),
      go);
    form.addEventListener("submit", doing(go, async () => {
      await pair(code ?? typed.value, name.value.trim());
      // Pairing works once, so the code is worth nothing now.
      history.replaceState(null, "", "/phone");
      await start();
    }));
    main.replaceChildren(
      house("quiet"),
      make("h1", { textContent: say("Trả lời agent từ đây", "Answer agents from here") }),
      make("p", { textContent: code
        ? say("Điện thoại này sẽ đồng ý hoặc từ chối thay bạn. Nó không giữ mật khẩu nào.", "This phone will say yes or no for you. It holds no password.")
        : say("Trong app Home Vault, mở Cài đặt, chọn Trả lời agent từ điện thoại, rồi quét mã QR.", "In the Home Vault app, open Settings, choose Answer agents from your phone, and scan the QR code.") }),
      form,
    );
  }

  function firstToHomeScreen(code) {
    const copy = make("button", { className: "main", textContent: say("Sao chép mã ghép", "Copy the pairing code") });
    copy.addEventListener("click", doing(copy, async () => {
      await navigator.clipboard.writeText(code);
      tell(say("Đã sao chép", "Copied"));
    }));
    const stay = make("button", { textContent: say("Dùng trong Safari, không có thông báo", "Use it in Safari, without notifications") });
    stay.addEventListener("click", () => welcome(code, true));
    main.replaceChildren(
      house("quiet"),
      make("h1", { textContent: say("Thêm vào màn hình chính", "Add it to your home screen") }),
      make("ol", { className: "card" },
        make("li", {}, copy),
        make("li", { textContent: say("Bấm nút Chia sẻ của Safari, rồi chọn Thêm vào MH chính.", "Press Safari's Share button, then Add to Home Screen.") }),
        make("li", { textContent: say("Mở Home Vault từ màn hình chính và dán mã.", "Open Home Vault from the home screen and paste the code.") })),
      stay,
    );
  }

  // --- answering ------------------------------------------------------------------

  let mine = null;
  let state = null;
  /** The cards on the page by the id of their question. What people chose there stays. */
  const cards = new Map();
  let list = null;
  let head = null;

  const TIMES = [
    [0, say("Một lần", "Once")],
    [1800, say("30 phút", "30 minutes")],
    [28800, say("8 giờ", "8 hours")],
    [604800, say("7 ngày", "7 days")],
    ["always", say("Tới khi thu hồi", "Until I stop it")],
  ];
  function long(seconds) {
    const [count, unit] = seconds % 86400 === 0 ? [seconds / 86400, say("ngày", "days")]
      : seconds % 3600 === 0 ? [seconds / 3600, say("giờ", "hours")]
      : [Math.ceil(seconds / 60), say("phút", "minutes")];
    return `${count} ${unit}`;
  }

  function card(question) {
    const { plan, passkey, change } = question;
    const who = called(question.agent);
    // A plan says itself how long it is for.
    const asked = plan === null ? null : plan === "always" ? "always" : plan.seconds;
    const times = asked === null ? TIMES : [
      [asked, asked === "always" ? TIMES[4][1] : say(`${long(asked)}, như agent xin`, `${long(asked)}, as asked`)],
      ...TIMES.filter(([time]) => time !== 0 && time !== asked),
    ];
    let chosen = times[0][0];
    const other = make("input", { type: "number", min: 1, max: 999, inputMode: "numeric", ariaLabel: say("Bao lâu", "How long") });
    const unit = make("select", { ariaLabel: say("Đơn vị", "Unit") },
      ...[[60, say("phút", "minutes")], [3600, say("giờ", "hours")], [86400, say("ngày", "days")]]
        .map(([value, words]) => make("option", { value, textContent: words })));
    const own = make("div", { className: "other", hidden: true }, other, unit);
    const row = make("fieldset", { className: "times" }, make("legend", { textContent: say("Cho phép trong", "Allow for") }));
    for (const [time, words] of [...times, ["other", say("Tự nhập", "Another time")]]) {
      const pick = make("input", { type: "radio", name: `time-${question.id}`, checked: time === chosen });
      pick.addEventListener("change", () => {
        chosen = time;
        own.hidden = time !== "other";
        if (time === "other") other.focus();
      });
      row.append(make("label", {}, pick, words));
    }

    const until = () => {
      const seconds = chosen === "other" ? Number(other.value) * Number(unit.value) : chosen;
      if (seconds === "always") return null;
      return Math.floor(Date.now() / 1000) + seconds;
    };
    const send = async (allow) => {
      if (allow && chosen === "other" && !(Number(other.value) >= 1)) {
        other.focus();
        return tell(say("Hãy nhập một số", "Type a number"));
      }
      const lasting = allow && chosen !== 0;
      const decision = { allow, ...(lasting && { plan: { items: question.items, until: until(), changes: change, purpose: question.purpose } }) };
      await answer(mine, question, decision);
      tell(allow ? say(`Đã cho phép ${who}`, `${who} may go on`) : say(`Đã từ chối ${who}`, `${who} was refused`));
      drop(question.id);
      heading();
    };
    const no = make("button", { type: "button", textContent: say("Từ chối", "Refuse") });
    no.addEventListener("click", doing(no, () => send(false)));
    const yes = make("button", { className: "main", textContent: say("Cho phép", "Allow") });
    const left = make("span", { className: "left" });
    const form = make("form", { className: "card ask" },
      make("p", { className: "who" }, make("b", { textContent: who }), ` ${passkey ? say("muốn lưu passkey mới vào", "wants to save a new passkey in") : say("muốn dùng", "wants to use")}`),
      make("h2", { textContent: things(question) }),
      question.purpose ? make("p", { textContent: say(`Nói là: “${question.purpose}”`, `Says: “${question.purpose}”`) }) : null,
      plan === null && question.command ? make("code", { textContent: question.command }) : null,
      change ? make("p", { className: "care", textContent: say("Việc này thay đổi dữ liệu, không chỉ xem.", "This changes something. It does not only look.") }) : null,
      passkey ? make("p", { className: "care", textContent: say("Muốn cho phép, hãy trả lời trong app trên máy tính.", "To allow it, answer in the app on your computer.") }) : row,
      passkey ? null : own,
      make("div", { className: "foot" }, left, no, passkey ? null : yes));
    form.addEventListener("submit", doing(yes, () => send(true)));
    const tick = () => {
      const seconds = question.expires - Date.now() / 1000;
      left.textContent = seconds > 90 ? say(`Còn ${Math.round(seconds / 60)} phút`, `${Math.round(seconds / 60)} minutes left`) : say(`Còn ${Math.max(0, Math.round(seconds))} giây`, `${Math.max(0, Math.round(seconds))} seconds left`);
      if (seconds <= 0) drop(question.id);
    };
    tick();
    return { form, tick };
  }

  function drop(id) {
    cards.get(id)?.form.remove();
    cards.delete(id);
  }

  function heading() {
    const many = cards.size;
    if (head.dataset.many === String(many)) return;
    head.dataset.many = many;
    head.replaceChildren(
      house(many ? "asked" : "quiet"),
      make("h1", { textContent: many === 0 ? say("Không ai đang chờ", "Nobody is waiting")
        : many === 1 ? say("Có agent gõ cửa", "An agent is at the door")
        : say(`${many} agent đang chờ`, `${many} agents are waiting`) }),
    );
  }

  async function look() {
    if (!mine || document.hidden) return;
    try {
      const open = await questions(mine);
      for (const id of [...cards.keys()]) if (!open.some((one) => one.id === id)) drop(id);
      for (const one of open) {
        if (cards.has(one.id)) continue;
        cards.set(one.id, card(one));
        list.append(cards.get(one.id).form);
      }
      heading();
    } catch (status) {
      if (status === 401) {
        await forget();
        mine = null;
        welcome();
        return tell(say("Điện thoại này đã bị gỡ", "This phone was removed"));
      }
      tell(why(status));
    }
  }

  // --- being woken ------------------------------------------------------------------

  const canPush = "serviceWorker" in navigator && "PushManager" in window && "Notification" in window;
  const bytes = (words) => Uint8Array.from(atob(words.replace(/-/g, "+").replace(/_/g, "/")), (one) => one.charCodeAt(0));

  async function wake() {
    if ((await Notification.requestPermission()) !== "granted") {
      return tell(say("Trình duyệt đang chặn thông báo của trang này", "The browser blocks notifications of this page"));
    }
    const { pushManager } = await navigator.serviceWorker.ready;
    // One for another key would be refused.
    await (await pushManager.getSubscription())?.unsubscribe();
    const { endpoint } = await pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: bytes(state.push_key) });
    await call("PUT", "/push", mine.token, { endpoint });
    state.push = true;
    foot();
  }

  let bottom = null;
  function foot() {
    const parts = [];
    if (canPush && state && !(state.push && Notification.permission === "granted")) {
      const on = make("button", { textContent: say("Bật thông báo", "Turn on notifications") });
      on.addEventListener("click", doing(on, wake));
      parts.push(make("div", { className: "card" },
        make("p", { textContent: say("Để biết ngay khi agent cần bạn. Thông báo đi qua dịch vụ của trình duyệt mà không kèm nội dung.", "So that you know at once when an agent needs you. They pass through the browser maker's service, without what they are about.") }), on));
    } else if (!canPush && isApple && !installed) {
      parts.push(make("p", { textContent: say("Muốn có thông báo, thêm trang này vào màn hình chính.", "For notifications, add this page to the home screen.") }));
    }
    const leave = make("button", { className: "link", textContent: say("Gỡ điện thoại này", "Remove this phone") });
    leave.addEventListener("click", doing(leave, async () => {
      if (!leave.dataset.sure) {
        leave.dataset.sure = "yes";
        leave.textContent = say("Bấm lần nữa để gỡ", "Press again to remove it");
        return;
      }
      await call("DELETE", "", mine.token);
      await forget();
      mine = null;
      welcome();
    }));
    parts.push(leave);
    bottom.replaceChildren(...parts);
  }

  async function start() {
    mine = (await own()) ?? null;
    if (!mine) {
      const code = location.hash.slice(1);
      return welcome(bytesOfCode(code) ? code : null);
    }
    cards.clear();
    head = make("header");
    list = make("section", { ariaLive: "polite" });
    bottom = make("footer");
    main.replaceChildren(head, list, bottom);
    heading();
    await look();
    if (!mine) return;
    state = await call("GET", "", mine.token).catch(() => null);
    foot();
  }

  if (canPush) void navigator.serviceWorker.register("/phone/worker.js", { scope: "/phone" }).catch(console.error);
  setInterval(look, 4000);
  setInterval(() => {
    for (const { tick } of cards.values()) tick();
    if (mine && head) heading();
  }, 1000);
  document.addEventListener("visibilitychange", look);
  // Another code was scanned while the page was open.
  addEventListener("hashchange", start);
  start().catch((error) => {
    console.error(error);
    // Browsers without HTTPS give a page no keys.
    main.replaceChildren(make("p", { textContent: say("Trang này cần HTTPS và một trình duyệt mới.", "This page needs HTTPS and a recent browser.") }));
  });
})();
