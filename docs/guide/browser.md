# safexslt in the browser

[The playground](https://pate2464.github.io/safexslt/) runs stylesheets in your browser. The same engine works in your own page:
browsers are [removing their XSLT support](https://developer.chrome.com/docs/web-platform/deprecating-xslt), and this doesn't need it.

It is the command `sxsltproc` compiled to WebAssembly, with a small JavaScript module around it. The download is about 2 MB
compressed.

## Get the files
Build them with Rust and Node, then put `safexslt.js`, `system.js` and `sxsltproc.wasm` from `web/` next to each other on your server:

```sh
rustup target add wasm32-wasip1
node web/build.mjs
```

## Transform
```js
import { load } from "./safexslt.js";

const xslt = await load(); // once: it downloads and compiles the engine
const { ok, output, messages } = xslt.transform(stylesheet, xml, {
  params: { title: "Report" },
  files: { "common.xsl": common },
});
```

| Option | Meaning |
|---|---|
| `params` | values of `xsl:param`, taken as text |
| `xpathParams` | values of `xsl:param` as XPath expressions, not for text from outside |
| `files` | other files by name, for `xsl:import`, `xsl:include`, `document()` and DTDs |
| `html` | read the input as HTML |
| `xinclude` | replace `xi:include` elements first |
| `fixed` | the [fixed mode](exact-and-fixed.md) |

| In the answer | Meaning |
|---|---|
| `ok` | false when there was an error; it doesn't throw |
| `output`, `bytes` | the result as text, and in the encoding the stylesheet asks for |
| `messages` | errors, warnings and `xsl:message` |
| `files` | what the stylesheet wrote with `exsl:document` |

`xslt.command(args, files)` runs `sxsltproc` with any arguments.

To show an old XML page that names its stylesheet, fetch both and put the result into the page:

```js
const text = (address) => fetch(address).then((answer) => answer.text());
const { output } = xslt.transform(await text("feed.xsl"), await text("feed.xml"));
document.querySelector("#feed").setHTMLUnsafe(output); // only with files that you trust
```

## Limits
- It has no network: fetch imported stylesheets and documents yourself and pass them in `files`.
- Browsers allow far less nesting than a program has. Templates that call each other thousands of times deep fail with a message.
- A stylesheet can run for a very long time and blocks its thread. Run stylesheets that you don't know in a
  [worker](../../web/playground/worker.js) and end it after a while, as the playground does.
- Dates are in UTC.
- `xsl:sort` with `lang` knows every language that the browser knows. Spaces and punctuation have the order of Unicode there, which can
  differ from Windows and Linux.
- It is not a stand-in for the browser's `XSLTProcessor`, which works on DOM nodes.
- A page with a content security policy needs `script-src 'wasm-unsafe-eval'`.
