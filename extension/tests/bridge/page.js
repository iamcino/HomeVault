// Only in the package for tests. Firefox does not let a test into the pages of
// an extension, so it asks from the test site.
window.addEventListener("message", async ({ data }) => {
  if (!data?.testAsks) return;
  const answer = await chrome.runtime.sendMessage({ testAsks: data.testAsks });
  window.postMessage({ testAnswer: answer, number: data.number }, "*");
});
