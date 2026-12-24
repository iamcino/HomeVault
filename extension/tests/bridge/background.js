// Only in the package for tests: does in the extension's own pages what people
// would do there.
const act = {
  press(document, { words }) {
    const buttons = [...document.querySelectorAll("button, summary")];
    const button = buttons.find((one) => `${one.textContent} ${one.ariaLabel}`.includes(words) && !one.disabled);
    button?.click();
    return !!button;
  },
  fill(document, { label, value }) {
    const labels = [...document.querySelectorAll("label")];
    const field = labels.find((one) => one.firstChild.textContent === label)?.querySelector("input, textarea");
    if (field) field.value = value;
    return !!field;
  },
  tell(document, { message }) {
    document.defaultView.chrome.runtime.sendMessage(message);
    return true;
  },
  reload(document) {
    document.defaultView.location.reload();
    return true;
  },
  text: (document) => document.body.innerText,
};

chrome.runtime.onMessage.addListener((message, _, reply) => {
  const asks = message?.testAsks;
  if (!asks) return false;
  if (asks.act === "open") {
    chrome.tabs.create({ url: asks.page, active: false });
    reply(true);
    return false;
  }
  const view = chrome.extension.getViews().find((one) => one.location.pathname === `/${asks.page}`);
  reply(view ? act[asks.act](view.document, asks) : null);
  return false;
});
