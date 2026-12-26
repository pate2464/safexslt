import { examples } from "./examples.js";

const $ = (id) => document.getElementById(id);
const LIMIT = 10_000; // milliseconds for one run
let worker, timer, running = false, again = false;

function start() {
  worker = new Worker("./worker.js", { type: "module" });
  worker.onmessage = ({ data }) => {
    if (data.ready) return run();
    clearTimeout(timer);
    running = false;
    if (data.failed) return say(`Could not load: ${data.failed}`, true);
    show(data);
    if (again) run();
  };
  worker.onerror = (event) => {
    clearTimeout(timer);
    running = false;
    say(`Something went wrong: ${event.message ?? "the worker did not start"}`, true);
  };
}

function say(text, bad = false) {
  $("status").textContent = text;
  $("status").classList.toggle("bad", bad);
}

function show({ ok, output, messages, files, ms }) {
  $("output").textContent = output;
  $("page").srcdoc = output;
  const made = files.length ? `The stylesheet also wrote: ${files.join(", ")}\n` : "";
  $("messages").textContent = messages + made;
  $("messages").hidden = !(messages + made);
  say(ok ? `Done in ${ms < 10 ? ms.toFixed(1) : Math.round(ms)} ms` : "Failed", !ok);
}

function run() {
  if (running) {
    again = true;
    return;
  }
  again = false;
  running = true;
  worker.postMessage({ style: $("style").value, input: $("input").value, html: $("html").checked, fixed: $("fixed").checked });
  timer = setTimeout(() => {
    worker.terminate();
    running = false;
    say(`Stopped after ${LIMIT / 1000} seconds`, true);
    const wait = worker;
    start();
    // The new worker must not start the same endless run by itself.
    const listen = worker.onmessage;
    worker.onmessage = (event) => (event.data.ready ? undefined : listen(event));
    wait.onmessage = null;
  }, LIMIT);
}

function pick(name) {
  const example = examples[name];
  $("style").value = example.style;
  $("input").value = example.input;
  $("html").checked = !!example.html;
  $("fixed").checked = false;
  view(!!example.page);
}

function view(page) {
  $("page").hidden = !page;
  $("output").hidden = page;
  $("as-page").setAttribute("aria-pressed", page);
  $("as-text").setAttribute("aria-pressed", !page);
}

// The link holds the texts after the `#`, which browsers don't send to the server.
async function pack(text, Kind) {
  const stream = new Blob([text]).stream().pipeThrough(new Kind("deflate-raw"));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}
async function toLink() {
  const state = JSON.stringify([$("style").value, $("input").value, $("html").checked, $("fixed").checked]);
  let binary = "";
  for (const byte of await pack(state, CompressionStream)) binary += String.fromCharCode(byte);
  return `${location.origin}${location.pathname}#${btoa(binary).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "")}`;
}
async function fromLink() {
  try {
    const binary = atob(location.hash.slice(1).replaceAll("-", "+").replaceAll("_", "/"));
    const bytes = await pack(Uint8Array.from(binary, (c) => c.charCodeAt(0)), DecompressionStream);
    const [style, input, html, fixed] = JSON.parse(new TextDecoder().decode(bytes));
    [$("style").value, $("input").value, $("html").checked, $("fixed").checked] = [String(style), String(input), !!html, !!fixed];
    return true;
  } catch {
    return false;
  }
}

for (const name of Object.keys(examples)) $("example").add(new Option(name));
$("example").onchange = () => {
  pick($("example").value);
  run();
};
let typing;
for (const id of ["style", "input"]) {
  $(id).oninput = () => {
    clearTimeout(typing);
    typing = setTimeout(run, 500);
  };
}
$("html").onchange = $("fixed").onchange = $("run").onclick = run;
$("as-text").onclick = () => view(false);
$("as-page").onclick = () => view(true);
$("share").onclick = async () => {
  const link = await toLink();
  history.replaceState(null, "", link);
  try {
    await navigator.clipboard.writeText(link);
    say("Link copied");
  } catch {
    say("The link is in the address bar");
  }
};
addEventListener("keydown", (event) => {
  if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) run();
});

if (location.hash.length > 1 && (await fromLink())) $("example").selectedIndex = -1;
else pick(Object.keys(examples)[0]);
start();
