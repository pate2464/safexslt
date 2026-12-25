"""Build crates/safexslt/src/parse/multi_tables.rs and the three files in multi_tables/, the rarer charsets with several bytes per character.

    python gen_multi.py <recorded.json>

recorded.json holds what the real xsltproc on Linux wrote for every character and read for every code, for each charset:
{name: {"write": {character number: hex}, "read": {hex: text}, "pairs": {two characters: hex}}}. Nothing is taken from
the sources or tables of an iconv. The codes of the IBM charsets with shifts start with 0e there.
"""
import json
import pathlib
import sys
import unicodedata

NAMES = {
    "big5-hkscs": "big5-hkscs big5hkscs",
    "euc-tw": "euc-tw euctw osf0005000a",
    "johab": "johab cp1361",
    "euc-jp-ms": "euc-jp-ms eucjp-ms eucjp-win",
    "euc-jisx0213": "euc-jisx0213",
    "shift_jisx0213": "shift_jisx0213 shiftjisx0213",
    "iso-ir-165": "",
}
IBM = "932 943 930 939 933 935 937 1371 1364 1388 1390 1399".split()
for n in IBM:
    NAMES[f"ibm{n}"] = f"ibm{n} ibm-{n} csibm{n}" + (f" cp{n}" if n not in ("932", "943") else "")
# The codes of the first one are those of the second one, with a few more or others.
BASE = {"ibm943": "ibm932", "ibm939": "ibm930", "ibm1390": "ibm930", "ibm1399": "ibm1390", "ibm1371": "ibm937"}
BASE |= {"ibm1364": "ibm933", "ibm1388": "ibm935"}


# Which file has the codes.
FILES = {
    "chinese": "big5-hkscs euc-tw iso-ir-165 ibm935 ibm937 ibm1371 ibm1388",
    "japanese": "euc-jp-ms euc-jisx0213 shift_jisx0213 ibm930 ibm932 ibm939 ibm943 ibm1390 ibm1399",
    "korean": "johab ibm933 ibm1364",
}


def runs(codes):
    """`codes` (number to character) as strings of characters with neighbouring numbers; short gaps become U+FFFD."""
    out = []
    for code, char in sorted(codes.items()):
        if out and code >> 8 == out[-1][0] >> 8 and code - out[-1][0] - len(out[-1][1]) < 8:
            out[-1][1].extend([0xFFFD] * (code - out[-1][0] - len(out[-1][1])) + [char])
        else:
            out.append((code, [char]))
    return out


def show(c):
    plain = unicodedata.category(chr(c))[0] in "LNPS" and unicodedata.bidirectional(chr(c)) not in ("R", "AL")
    return "\\u{%x}" % c if not plain or c == 0xFFFD else "\\" + chr(c) if c in (0x22, 0x5C) else chr(c)


def expand(name, tables):
    """What the finished tables say: code to character, and character to code."""
    chars, codes = {}, {}
    for layer in tables[name]["layers"]:
        for code, c in layer.items():
            chars[code], codes[c] = c, code
    return chars, codes


def main(recorded):
    sets = json.loads(pathlib.Path(recorded).read_text(encoding="utf-8"))
    tables, out = {}, {}
    # A charset stands after the one it is built on.
    order = sorted(NAMES, key=lambda n: (n in BASE, BASE.get(n) in BASE))
    for name in order:
        seen = sets[name]
        shift = any(code.startswith("0e") and len(code) == 6 for code in seen["write"].values())
        number = lambda code: int(code[2:] if shift and len(code) > 2 else code, 16)
        write = {int(c): number(code) for c, code in seen["write"].items()}
        read = {number(code): ord(text) for code, text in seen["read"].items()}
        layers = list(tables[BASE[name]]["layers"]) if name in BASE else []
        tables[name] = {"layers": layers}
        have, _ = expand(name, tables)
        layers.append({code: c for code, c in read.items() if have.get(code) != c})
        chars, codes = expand(name, tables)
        ascii_like = lambda table: {**({c: c for c in range(128)} if not shift else {}), **table}
        chars, codes = ascii_like(chars), ascii_like(codes)
        # No document can have the control characters, and the codes of ISO-IR-165 are only used after an escape.
        skip = 0 if shift else 0x80 if name == "iso-ir-165" else 0x20
        reads = sorted(code for code in chars if code not in read and code >= skip)
        writes = sorted((c, write.get(c, 0xFFFFFFFF)) for c in {*codes, *write} if codes.get(c) != write.get(c) and (c >= skip or c in write))
        pairs = sorted((text, number(code)) for text, code in seen.get("pairs", {}).items())
        const = name.upper().replace("-", "_")
        body = "".join(f'    (0x{code:04X}, "{"".join(map(show, text))}"),\n' for code, text in runs(layers[-1]))
        out[name] = (f"\n#[rustfmt::skip]\npub static {const}: Runs = &[\n{body}];\n")
        used, at = [const], name
        while at in BASE:
            at = BASE[at]
            used.insert(0, at.upper().replace("-", "_"))
        lines = lambda items: "".join("            " + ", ".join(items[i : i + 8]) + ",\n" for i in range(0, len(items), 8))
        tables[name]["rust"] = (
            f"    Multi {{\n        names: &[{', '.join(chr(34) + n + chr(34) for n in NAMES[name].split() or [name])}],\n"
            f"        shifts: {str(shift).lower()},\n        layers: &[{', '.join(used)}],\n"
            f"        unread: &[\n{lines([f'0x{c:04X}' for c in reads])}        ],\n"
            f"        writes: &[\n{lines([f'(0x{c:04X}, 0x{code:04X})' if code != 0xFFFFFFFF else f'(0x{c:04X}, NONE)' for c, code in writes])}        ],\n"
            f"        pairs: &[\n{lines([f'({chr(34)}{chr(92)}u{{{ord(t[0]):x}}}{chr(92)}u{{{ord(t[1]):x}}}{chr(34)}, 0x{code:04X})' for t, code in pairs])}        ],\n    }},\n"
        )
        print(name, "reads", len(read), "writes", len(write), "new", len(layers[-1]), "unread", len(reads), "other", len(writes), "pairs", len(pairs))
    here = pathlib.Path(__file__).resolve().parents[4]
    parse = here / "crates/safexslt/src/parse"
    text = HEAD + "".join(tables[n]["rust"] for n in NAMES) + "];\n"
    (parse / "multi_tables.rs").write_text(text, encoding="utf-8", newline="\n")
    (parse / "multi_tables").mkdir(exist_ok=True)
    for file, names in FILES.items():
        text = FILE.replace("WHICH", file.capitalize()) + "".join(out[n] for n in names.split())
        (parse / "multi_tables" / f"{file}.rs").write_text(text, encoding="utf-8", newline="\n")
        print(file, len(text.encode()), "bytes")


HEAD = '''//! GENERATED by `docs/generators/charsets/gen_multi.py`: do not edit by hand.
//!
//! The rarer charsets with several bytes per character that the real xsltproc reads and writes on Linux, where libxml2
//! asks the iconv of the system. Every entry was found by letting that program write every character and read the codes.

mod chinese;
mod japanese;
mod korean;

use chinese::*;
use japanese::*;
use korean::*;

/// Codes that follow each other: the first one and the characters. U+FFFD is a code without one.
type Runs = &'static [(u32, &'static str)];

/// A charset whose characters have between one and four bytes. The number of a code has its bytes, the first one highest.
pub struct Multi {
    /// The names it is known by, in lower case. The first one is for messages.
    pub names: &'static [&'static str],
    /// Codes with two bytes stand between the bytes 0x0E and 0x0F. Otherwise the bytes below 0x80 are ASCII where
    /// nothing else is said.
    pub shifts: bool,
    /// The codes. What a later one says counts more.
    pub layers: &'static [Runs],
    /// Codes that can't be read, although the layers have them.
    pub unread: &'static [u32],
    /// Characters that are written in another way than they are read.
    pub writes: &'static [(u32, u32)],
    /// Two characters with one code.
    pub pairs: &'static [(&'static str, u32)],
}

/// In `writes`: the character has no code.
pub const NONE: u32 = u32::MAX;

/// All of them.
#[rustfmt::skip]
pub static MULTI: &[Multi] = &[
'''
FILE = '''//! GENERATED by `docs/generators/charsets/gen_multi.py`: do not edit by hand.
//!
//! WHICH codes, found by asking the real xsltproc; see [`super`].

use super::Runs;
'''
main(sys.argv[1])
