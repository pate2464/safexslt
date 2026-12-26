// Compares the WebAssembly build with the native command on the same machine, over tests/cases:
// `node web/test.mjs [target/release/sxsltproc]`. Also a few checks of the JavaScript interface.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { availableParallelism } from "node:os";
import { join, relative, resolve } from "node:path";
import { load } from "./safexslt.js";

// What can't be the same: the clock, random numbers, memory limits, and nesting that no browser has the stack for.
const LEFT_OUT = /date:|math:random|math:highest-random|generate-id|system-property|crypto:rc4/;
// These depend on the languages that the machine has installed.
const LANGUAGES = /^(sort-)?lang-|^fixed-case-order$/;
// Here the folder of the stylesheet is the root of all files, so `file:///part.xsl` and one `../` too many still find it.
const ROOT = /^(doc-file-rel|import-(file-rel|file-slash|pct20|two-slash|upper-localhost)|xinclude-base-with-marks)$/;
const xslt = await load();
const XSL = 'xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="1.0"';

const greeting = `<xsl:stylesheet ${XSL}><xsl:import href="lib/part.xsl"/><xsl:param name="who"/><xsl:output omit-xml-declaration="yes"/>
  <xsl:template match="/"><xsl:message>hello</xsl:message><p><xsl:value-of select="$who"/><xsl:call-template name="part"/></p></xsl:template></xsl:stylesheet>`;
const part = `<xsl:stylesheet ${XSL}><xsl:template name="part">!<xsl:value-of select="document('../data.xml')/d"/></xsl:template></xsl:stylesheet>`;
let run = xslt.transform(greeting, "<r/>", { params: { who: "it's \"Ä\"" }, files: { "lib/part.xsl": part, "data.xml": "<d>7</d>" } });
assert.deepEqual([run.ok, run.output, run.messages], [true, '<p>it\'s "Ä"!7</p>\n', "hello\n"]);
run = xslt.transform(`<xsl:stylesheet ${XSL}><xsl:template match="/"><xsl:nothing/></xsl:template>`, "<r/>");
assert.equal(run.ok, false);
assert.match(run.messages, /style\.xsl:1: parser error/);
run = xslt.transform(`<xsl:stylesheet ${XSL} xmlns:e="http://exslt.org/common" extension-element-prefixes="e"><xsl:template match="/">
  <e:document href="out/a.txt" method="text">text</e:document></xsl:template></xsl:stylesheet>`, "<r/>");
assert.equal(new TextDecoder().decode(run.files["out/a.txt"]), "text");
run = xslt.transform(`<xsl:stylesheet ${XSL}><xsl:output encoding="ISO-8859-1"/><xsl:template match="/"><a>é</a></xsl:template></xsl:stylesheet>`, "<r/>");
assert.match(run.output, /<a>é<\/a>/);
run = xslt.transform(`<xsl:stylesheet ${XSL}><xsl:template match="/" name="a"><xsl:call-template name="a"/></xsl:template></xsl:stylesheet>`, "<r/>");
assert.equal(run.ok, false);

const words = "<r><w>zebra</w><w>Ärger</w><w>Apfel</w><w>ähnlich</w></r>";
const sorted = (language) =>
  xslt.transform(`<xsl:stylesheet ${XSL}><xsl:output method="text"/><xsl:template match="/"><xsl:for-each select="r/w"><xsl:sort lang="${language}"/>
    <xsl:value-of select="concat(., ' ')"/></xsl:for-each></xsl:template></xsl:stylesheet>`, words).output;
assert.equal(sorted("de"), "ähnlich Apfel Ärger zebra ");
assert.equal(sorted("sv"), "Apfel zebra ähnlich Ärger ");

const native = resolve(process.argv[2] ?? "target/release/sxsltproc");
const root = "tests/cases";
const filesIn = (folder) => {
  const found = {};
  const walk = (at) => {
    for (const name of readdirSync(at)) {
      const path = join(at, name);
      if (statSync(path).isDirectory()) walk(path);
      else found[relative(folder, path).replaceAll("\\", "/")] = readFileSync(path);
    }
  };
  walk(folder);
  return found;
};
const nativeRun = (args, cwd) =>
  new Promise((done) => {
    const child = spawn(native, args, { cwd, stdio: ["ignore", "pipe", "ignore"], env: { ...process.env, TZ: "UTC", XML_CATALOG_FILES: "" } });
    const parts = [];
    child.stdout.on("data", (data) => parts.push(data));
    child.on("close", (status) => done({ status, out: Buffer.concat(parts) }));
  });

const names = readdirSync(root).filter((n) => existsSync(join(root, n, "style.xsl")) && existsSync(join(root, n, "input.xml")));
let same = 0, deep = 0;
const other = [];
async function worker() {
  for (let name = names.pop(); name; name = names.pop()) {
    if (LANGUAGES.test(name) || ROOT.test(name)) continue;
    const folder = join(root, name);
    const optionsFile = join(folder, "options.json");
    const options = existsSync(optionsFile) ? JSON.parse(readFileSync(optionsFile)) : [];
    if (existsSync(join(folder, "params.json")) || !Array.isArray(options) || options.some((o) => /^--?(o|output|profile|timing|writesubtree|load-trace|path)$/.test(o))) continue;
    const files = filesIn(folder);
    if (LEFT_OUT.test(files["style.xsl"].toString("latin1"))) continue;
    // These write files into the folder of the case.
    if (/:document|:output |:write|:open/.test(files["style.xsl"].toString("latin1").replaceAll("xsl:output", ""))) continue;
    const args = [...options, "style.xsl", "input.xml"];
    const [theirs, ours] = [await nativeRun(args, folder), xslt.command(args, files)];
    if (ours.messages.includes("too deeply for this browser")) deep += 1;
    else if (ours.status === theirs.status && theirs.out.equals(ours.bytes)) same += 1;
    else other.push(`${name}: status ${ours.status} and ${theirs.status}, ${ours.bytes.length} and ${theirs.out.length} bytes`);
  }
}
await Promise.all(Array.from({ length: Math.min(8, availableParallelism()) }, worker));
console.log(`${same} the same, ${deep} nested too deeply, ${other.length} different`);
for (const line of other.sort()) console.log("  " + line);
if (process.env.STRICT && other.length) process.exitCode = 1;
