// Runs the stylesheets away from the page, so that one without an end can be stopped.
import { load } from "./safexslt.js";

const ready = load();
ready.then(() => postMessage({ ready: true }), (error) => postMessage({ failed: String(error) }));
onmessage = async ({ data }) => {
  const xslt = await ready;
  const start = performance.now();
  const { ok, output, messages, files } = xslt.transform(data.style, data.input, { html: data.html, fixed: data.fixed });
  postMessage({ ok, output, messages, files: Object.keys(files), ms: performance.now() - start });
};
