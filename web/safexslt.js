// safexslt in the browser: XSLT 1.0 and EXSLT, with the output of libxslt.
//
//   import { load } from "safexslt";
//   const xslt = await load();
//   const { output } = xslt.transform(stylesheet, xml, { params: { title: "Report" } });
//
// The WebAssembly file is the command `sxsltproc`. Every run gets a fresh instance and its own files in memory, so runs can't
// disturb each other, and a stylesheet sees nothing but what it is given.
import { System, Exit } from "./system.js";

const encoder = new TextEncoder();
const asBytes = (data) => (typeof data === "string" ? encoder.encode(data) : new Uint8Array(data));

/** Loads the WebAssembly file: from beside this module, or from what is given (bytes, a `Response` or a `WebAssembly.Module`). */
export async function load(source) {
  if (source instanceof WebAssembly.Module) return new Xslt(source);
  if (source === undefined) {
    const address = new URL("./sxsltproc.wasm", import.meta.url);
    // Node's fetch doesn't open files.
    source = address.protocol === "file:" ? await (await import("node:fs/promises")).readFile(address) : await fetch(address);
  }
  if (typeof Response !== "undefined" && source instanceof Response) {
    if (!source.ok) throw new Error(`safexslt: ${source.url} answered ${source.status}`);
    source = await source.arrayBuffer();
  }
  return new Xslt(await WebAssembly.compile(source));
}

export class Xslt {
  #module;

  constructor(module) {
    this.#module = module;
  }

  /**
   * Transforms `input` with `stylesheet`; both are text or bytes. It never throws for a faulty stylesheet: `ok` is false then,
   * and `messages` says why. See `safexslt.d.ts` for the options and the answer.
   */
  transform(stylesheet, input, options = {}) {
    const { params = {}, xpathParams = {}, files = {}, html = false, xinclude = false, fixed = false } = options;
    const args = [];
    if (html) args.push("--html");
    if (xinclude) args.push("--xinclude");
    if (fixed) args.push("--fixed");
    for (const [name, value] of Object.entries(params)) args.push(...textParam(name, String(value)));
    for (const [name, value] of Object.entries(xpathParams)) args.push("--param", name, String(value));
    const given = { ...files, "style.xsl": stylesheet, "input.xml": input };
    const run = this.command([...args, "style.xsl", "input.xml"], given);
    return { ok: run.status === 0, ...run };
  }

  /** Runs `sxsltproc` with these arguments and files (name to text or bytes). */
  command(args, files = {}) {
    const system = new System(["sxsltproc", ...args], new Map(Object.entries(files).map(([name, data]) => [name, asBytes(data)])));
    const instance = new WebAssembly.Instance(this.#module, { wasi_snapshot_preview1: system.calls });
    system.memory = instance.exports.memory;
    let status = 0;
    let stopped = "";
    try {
      instance.exports._start();
    } catch (error) {
      if (error instanceof Exit) {
        status = error.status;
      } else if (error instanceof RangeError || /recursion/i.test(error?.message)) {
        // Browsers give WebAssembly far less stack than a program has.
        status = 10;
        stopped = "safexslt: the templates or expressions are nested too deeply for this browser\n";
      } else if (error instanceof WebAssembly.RuntimeError) {
        status = 10;
        stopped = `safexslt: the run was stopped (${error.message})\n`;
      } else {
        throw error;
      }
    }
    const bytes = system.written(1);
    const messages = new TextDecoder().decode(system.written(2)) + stopped;
    return { status, bytes, messages, files: system.changed(), get output() { return decode(bytes); } };
  }
}

/** xsltproc refuses a text with both kinds of quotes; an expression can put it together. */
function textParam(name, text) {
  if (!text.includes("'") || !text.includes('"')) return ["--stringparam", name, text];
  return ["--param", name, `concat("${text.replaceAll('"', `", '"', "`)}")`];
}

/** The text of a result: by its byte order mark, by the encoding that it names itself, else UTF-8. */
function decode(bytes) {
  let label = "utf-8";
  if (bytes[0] === 0xff && bytes[1] === 0xfe) label = "utf-16le";
  else if (bytes[0] === 0xfe && bytes[1] === 0xff) label = "utf-16be";
  else {
    const head = String.fromCharCode(...bytes.subarray(0, 1024));
    label = (/^<\?xml[^>]*?encoding=["']([\w.:-]+)/.exec(head) ?? /<meta[^>]*?charset=["']?([\w.:-]+)/i.exec(head))?.[1] ?? label;
  }
  try {
    return new TextDecoder(label).decode(bytes);
  } catch {
    return new TextDecoder().decode(bytes);
  }
}
