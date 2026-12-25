"""Struct layouts of the C libraries, as the C compilers see them (run on Windows, with WSL for the Linux half).

  uv run --project harness python harness/capi/layouts.py

For every `#[repr(C)]` struct of safexslt-capi and safexslt-exslt-capi that mirrors one of libxml2 or libxslt, a C program
prints size and field offsets from the real headers: MSVC for 64-bit Windows (`long` has 4 bytes), gcc for Linux and macOS
(8 bytes). The numbers become compile-time assertions in each crate's `src/layout_checks.rs`.
"""

from __future__ import annotations

import re
import subprocess
import sys
import tempfile
from pathlib import Path

import build

CRATES = {"safexslt-capi": ["libxml2.rs", "libxslt.rs", "context.rs"], "safexslt-exslt-capi": ["layout.rs"]}
# Rust names that differ from the C ones.
STRUCTS = {"RuntimeExtra": "_xsltRuntimeExtra", "XsltElemPreComp": "_xsltElemPreComp", "XsltStackElem": "_xsltStackElem", "XmlAttrDecl": "_xmlAttribute"}
RENAMED = {"type_": "type", "match_": "match", "use_": "use", "ref_": "ref", "url": "URL",
           **{f"{n}_{what}": f"{n}_{what}_unused" for n in ("nb", "max") for what in ("variables", "funcs")}}
SKIP = {"EntityCtx"}
VIEWS = {"XmlXPathCompExpr", "XmlParserInputBuffer", "XmlParserInput"}  # the first fields only; libxml2 allocates these
HEAD = """#include <stdio.h>
#include <stddef.h>
#include <libxml/tree.h>
#include <libxml/xpathInternals.h>
#include <libxml/entities.h>
#include <libxml/parser.h>
#include <libxslt/xsltInternals.h>
#include <libxslt/numbersInternals.h>
#include <libxml/pattern.h>
#ifdef LIBXML_PATTERN_ENABLED
#define XPATH_STREAMING
#endif
typedef struct _xmlXPathStepOp xmlXPathStepOp;
@@
int main(void) {
"""


def mirrors(crate: str) -> list[tuple[str, str, str, list[str], bool]]:
    """File, Rust name, C name, fields, and whether the struct says that it stops early."""
    out = []
    for name in CRATES[crate]:
        lines = (build.ROOT / "crates" / crate / "src" / name).read_text(encoding="utf-8").splitlines()
        for i, line in enumerate(lines):
            if line != "#[repr(C)]":
                continue
            start = next(k for k in range(i, len(lines)) if "struct " in lines[k])
            rust = re.search(r"struct (\w+)", lines[start])[1]
            end = lines.index("}", start)
            first = i
            while lines[first - 1].startswith(("///", "#[")):
                first -= 1
            fields = [m[1] for row in lines[start + 1:end] if (m := re.match(r"    (?:pub(?:\(crate\))? )?(\w+):", row))]
            if rust not in SKIP:
                prefix = rust in VIEWS or name == "layout.rs" and "prefix" in " ".join(lines[first:start]).lower()
                out.append((name.removesuffix(".rs"), rust, STRUCTS.get(rust, "_" + rust[0].lower() + rust[1:]), fields, prefix))
    return out


def program(structs: list) -> str:
    # libxml2 keeps this struct to itself, so its text comes from the source.
    private = (build.SRC / build.VERSIONS["libxml2"] / "xpath.c").read_text(encoding="utf-8", errors="replace")
    private = private[private.index("struct _xmlXPathCompExpr {"):]
    lines = [HEAD.replace("@@", private[:private.index("};") + 2])]
    for file, rust, c, fields, _ in structs:
        lines.append(f'printf("{rust} size %d\\n", (int)sizeof(struct {c}));')
        lines += [f'printf("{rust} {f} %d\\n", (int)offsetof(struct {c}, {RENAMED.get(f, f)}));' for f in fields if not f.startswith("_pad")]
    return "\n".join([*lines, "return 0; }"])


def numbers(source: str) -> list[dict[tuple[str, str], int]]:
    out = []
    with tempfile.TemporaryDirectory() as tmp:
        box = Path(tmp)
        (box / "layouts.c").write_text(source)
        env = build.vs_env()
        inc = build.OUT / "include"
        build.run(["cl", "/nologo", "/W0", f"/I{inc}", f"/I{inc / 'libxml2'}", "layouts.c"], env, box)
        texts = [subprocess.run([str(box / "layouts.exe")], capture_output=True, text=True, check=True).stdout]
        script = "d=$(mktemp -d) && cat > $d/l.c && gcc -w -I/opt/judge/include -I/opt/judge/include/libxml2 -o $d/l $d/l.c && $d/l; rm -rf $d"
        r = subprocess.run(["wsl", "-d", "Ubuntu-24.04", "--", "bash", "-c", script.replace("$", "\\$")], input=source.encode(), capture_output=True)
        if not r.stdout:
            sys.exit(r.stderr.decode("utf-8", "replace")[-3000:])
        texts.append(r.stdout.decode())
    for text in texts:
        out.append({(s, f): int(n) for s, f, n in (line.split() for line in text.splitlines())})
    return out


def main() -> int:
    for crate in CRATES:
        structs = mirrors(crate)
        windows, unix = numbers(program(structs))
        uses: dict[str, list[str]] = {}
        body = []
        for file, rust, _, fields, prefix in structs:
            if file != "context":
                uses.setdefault(file, []).append(rust)
            path = rust if file != "context" else f"crate::{file}::{rust}"
            rows = [f"    {f}: {windows[rust, f]}, {unix[rust, f]};" for f in fields if (rust, f) in windows]
            size = "" if prefix else f" = {windows[rust, 'size']}, {unix[rust, 'size']}"
            body.append(f"layout! {{ {path}{size};\n" + "\n".join(rows) + "\n}")
        imports = "\n".join(f"use crate::{f}::{{{', '.join(sorted(n))}}};" for f, n in sorted(uses.items()))
        target = build.ROOT / "crates" / crate / "src" / "layout_checks.rs"
        target.write_text(f"""//! Size and field offsets of the C structs, checked while compiling.
//!
//! GENERATED by `harness/capi/layouts.py` from the headers of libxml2 2.11.9 and libxslt 1.1.45,
//! compiled with MSVC (first number, `long` has 4 bytes) and gcc (second number, 8 bytes; macOS
//! uses the same sizes). A struct without a size is a view of the beginning of the C struct.

{imports}

macro_rules! layout {{
    ($name:path $(= $windows:literal, $unix:literal)?; $($field:ident: $w:literal, $u:literal;)*) => {{
        const _: () = {{
            $(assert!(size_of::<$name>() == if cfg!(windows) {{ $windows }} else {{ $unix }});)?
            $(assert!(core::mem::offset_of!($name, $field) == if cfg!(windows) {{ $w }} else {{ $u }});)*
        }};
    }};
}}

""" + "\n\n".join(body) + "\n", encoding="utf-8", newline="\n")
        subprocess.run(["rustfmt", "--edition", "2024", str(target)], check=True)
        print(f"{crate}: {len(structs)} structs, {len(windows) - len(structs)} fields")
    return 0


if __name__ == "__main__":
    sys.exit(main())
