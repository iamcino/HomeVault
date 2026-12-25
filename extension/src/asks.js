// What agents wait for, wherever they run, and phones that may answer them.

globalThis.homeVaultAsks = ({ tell, manage, say, button, called, step }) => {
  const { text, make, icon, ask } = globalThis.homeVault;
  const place = make("section", { className: "door", label: text("agents") });
  place.removeAttribute("title");
  /** The cards by the id of what is asked. What people chose there stays. */
  const cards = new Map();
  /** A list that was asked for before the answer still has them. */
  const answered = new Set();

  const DAY = 86400;
  const long = (count, unit) =>
    new Intl.NumberFormat(document.documentElement.lang, { style: "unit", unit, unitDisplay: "long" }).format(count);
  const time = (seconds) =>
    seconds % DAY === 0 ? long(seconds / DAY, "day")
      : seconds % 3600 === 0 ? long(seconds / 3600, "hour")
      : long(Math.ceil(seconds / 60), "minute");

  function card({ id, agent, items, purpose, command, change, passkey, plan, expires }) {
    const who = called(agent);
    const things = items.join(", ") || text("unknownItem");
    // A plan says itself how long it is for.
    const asked = plan === null ? "once" : plan === "always" ? "always" : plan.seconds;
    const words = (one) => (one === "once" ? text("timeOnce") : one === "always" ? text("timeAlways") : time(one));
    const choices = [asked, 1800, 28800, 604800, "always"].filter((one, at, all) => all.indexOf(one) === at);
    const pick = make("select", { ariaLabel: text("allowFor") });
    for (const one of choices) {
      const label = plan !== null && one === asked && one !== "always" ? text("asAsked", words(one)) : words(one);
      pick.append(make("option", { value: one, textContent: label }));
    }
    pick.append(make("option", { value: "other", textContent: text("timeOther") }));
    const count = make("input", { type: "number", min: 1, max: 999, hidden: true, ariaLabel: text("howLong") });
    const unit = make("select", { hidden: true, ariaLabel: text("unit") });
    const name = (unit) =>
      new Intl.NumberFormat(document.documentElement.lang, { style: "unit", unit, unitDisplay: "long" })
        .formatToParts(2).find((part) => part.type === "unit").value;
    for (const [value, one] of [[60, "minute"], [3600, "hour"], [DAY, "day"]]) unit.append(make("option", { value, textContent: name(one) }));
    pick.addEventListener("change", () => {
      count.hidden = unit.hidden = pick.value !== "other";
      if (!count.hidden) count.focus();
    });

    const password = make("input", { type: "password", placeholder: text("master"), ariaLabel: text("masterToAllow"), autocomplete: "off" });

    const reply = () => {
      if (passkey || pick.value === "once") return "once";
      if (pick.value === "always") return { for: "always" };
      return { for: { seconds: pick.value === "other" ? Number(count.value) * Number(unit.value) : Number(pick.value) } };
    };
    const send = async (reply) => {
      no.disabled = yes.disabled = true;
      const done = await tell({ type: "answer", password: password.value, id, reply });
      no.disabled = yes.disabled = false;
      if (done) {
        answered.add(id);
        drop(id);
        say(text(reply === "no" ? "wasRefused" : "mayGoOn", who));
      }
    };
    const no = button("wide", text("refuse"), () => send("no"));
    const yes = make("button", { type: "submit", className: "wide main", textContent: text("allow") });
    const left = make("p");
    const form = make(
      "form",
      { className: "group", noValidate: true },
      icon("agent"),
      make(
        "div",
        {},
        make("b", { textContent: text(passkey ? "wantsPasskey" : "wantsToUse", who, things) }),
        purpose ? make("p", { textContent: text("agentSays", purpose) }) : null,
        plan === null && command ? make("code", { textContent: command }) : null,
        change ? make("p", { className: "trouble", textContent: text("changesThings") }) : null,
        left,
      ),
      // A new passkey is saved once, so there is no time to choose.
      make("div", { className: "answers" }, ...(passkey ? [] : [pick, count, unit]), password, no, yes),
    );
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      if (!count.hidden && !(Number(count.value) >= 1)) {
        count.focus();
        return say(text("typeNumber"), true);
      }
      if (!password.value) {
        password.focus();
        return say(text("masterToAllow"), true);
      }
      send(reply());
    });
    const tick = () => {
      const seconds = Math.max(0, Math.round(expires - Date.now() / 1000));
      left.textContent = text("leftTime", seconds > 90 ? time(Math.round(seconds / 60) * 60) : long(seconds, "second"));
      if (!seconds) drop(id);
    };
    tick();
    return { form, tick };
  }

  function drop(id) {
    cards.get(id)?.form.remove();
    cards.delete(id);
  }

  async function look() {
    // Nobody pressed anything, so a server out of reach is no news here.
    const { asks } = await ask({ type: "asks" });
    if (!asks) return;
    for (const id of cards.keys()) if (!asks.some((one) => one.id === id)) drop(id);
    for (const one of asks) {
      if (cards.has(one.id) || answered.has(one.id)) continue;
      cards.set(one.id, card(one));
      place.append(cards.get(one.id).form);
    }
  }

  function clear() {
    for (const id of cards.keys()) drop(id);
  }

  setInterval(() => cards.forEach(({ tick }) => tick()), 1000);

  /** Shows a code for a phone until one is there. `done` gets its name, or
      nothing when the code ran out. */
  async function pair(qrCode, done) {
    const made = await manage({ call: "add_phone" });
    if (!made) return;
    const picture = qrCode(made.qr);
    step({
      title: text("pairPhone"),
      hint: text("pairPhoneSteps"),
      parts: [picture],
    });
    for (const end = Date.now() + 15 * 60000; Date.now() < end; ) {
      await new Promise((wait) => setTimeout(wait, 2000));
      const { phones } = await ask({ type: "manage", ask: { call: "phones" } });
      const phone = phones?.find((one) => one.id === made.id);
      if (phone) return picture.isConnected && done(phone.name);
      if (!picture.isConnected) {
        await ask({ type: "manage", ask: { call: "remove_phone", id: made.id } });
        return;
      }
    }
    done();
  }

  return { place, look, clear, pair };
};
