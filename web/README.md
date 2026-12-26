# safexslt for JavaScript

XSLT 1.0 and EXSLT for browsers and Node, with the output of libxslt. It is the command `sxsltproc` of
[safexslt](https://github.com/pate2464/safexslt), written in Rust and compiled to WebAssembly.
[Try it in your browser](https://pate2464.github.io/safexslt/).

```js
import { load } from "safexslt";

const xslt = await load();
const { ok, output, messages } = xslt.transform(stylesheet, xml, { params: { title: "Report" } });
```

[The guide](https://github.com/pate2464/safexslt/blob/main/docs/guide/browser.md) has the options and the limits.
