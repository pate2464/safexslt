"""Build crates/safexslt/src/parse/wide_tables.rs, the Chinese and Korean charsets, by asking the real xsltproc on Linux.

    python gen_wide.py write <dir>                  chars.xml with every character, outs.xsl, and names.xml
    (real) outs.xsl chars.xml                       writes them all in each charset: o-<name>.bin
    (real) ask.xsl names.xml > <dir>/names.txt      which names it knows
    python gen_wide.py read <dir>                   documents with every pair of bytes that wasn't written
    (real) ask.xsl ask.xml > <dir>/answers.txt      what it reads for them
    python gen_wide.py table <dir>                  write the Rust file

Nothing is taken from the sources or tables of an iconv: every entry is what the program printed. ask.xsl is the one of
gen_charsets.py. The program is slow with so many documents: about 13 ms for each.
"""
import itertools
import pathlib
import sys
import unicodedata

CHARS = [c for c in range(0x80, 0xFFFE) if not 0xD800 <= c < 0xE000]
NAMES = {
    "gb2312": "gb2312 csgb2312 euc-cn euccn cn-gb gb_2312-80 gb2312-80 x-euc-cn iso-ir-58 chinese",
    "gbk": "gbk cp936 ms936 windows-936 x-gbk",
    "gb18030": "gb18030 gb18030-2000 gb18030-2005",
    "big5": "big5 big-5 csbig5 cn-big5 big5-tw bigfive big-five cp950 windows-950 x-big5",
    "euc-kr": "euc-kr euckr cseuckr euc_kr ks_c_5601-1987 korean ksc5601 ks_c_5601-1989 iso-ir-149",
    "uhc": "uhc cp949 ms949 windows-949 oscp949 x-windows-949",
}
HIGH = range(0xA1, 0xFF)
LEADS = range(0x81, 0xFF)
PAIRS = {
    "gb2312": (HIGH, HIGH),
    "gbk": (LEADS, [*range(0x40, 0x7F), *range(0x80, 0xFF)]),
    "big5": (LEADS, [*range(0x40, 0x7F), *HIGH]),
    "euc-kr": (HIGH, HIGH),
    "uhc": (LEADS, [*range(0x41, 0x5B), *range(0x61, 0x7B), *range(0x81, 0xFF)]),
}
XSL = """<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:output method="text" encoding="UTF-8"/>
<xsl:template match="/"><xsl:for-each select="//f"><xsl:value-of select="concat(@k,' ')"/><xsl:value-of select="document(@h)/a"/><xsl:text>&#10;</xsl:text></xsl:for-each></xsl:template></xsl:stylesheet>"""


def document(where, path, name, body):
    (where / path).write_bytes(b'<?xml version="1.0" encoding="' + name.encode() + b'"?><a>' + body + b"</a>")


def write(where):
    show = lambda c: f"&#{c};" if unicodedata.category(chr(c))[0] in "CZ" else chr(c)
    text = "<a>" + "".join(show(c) + "\n" for c in CHARS) + "</a>"
    (where / "chars.xml").write_text(text, encoding="utf-8", newline="\n")
    outs = "".join(
        f'<e:document href="{(where / f"o-{n}.bin").as_posix()}" method="text" encoding="{n}"><xsl:value-of select="a"/></e:document>'
        for n in NAMES
    )
    (where / "outs.xsl").write_text(
        '<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:e="http://exslt.org/common" '
        f'extension-element-prefixes="e"><xsl:template match="/">{outs}</xsl:template></xsl:stylesheet>'
    )
    asks = []
    for name in " ".join(NAMES.values()).split():
        document(where, f"n-{name}.xml", name, b"yes")
        asks.append(f'<f k="{name}" h="n-{name}.xml"/>')
    (where / "names.xml").write_text("<q>" + "".join(asks) + "</q>")
    (where / "ask.xsl").write_text(XSL)


def written(where, name):
    lines = (where / f"o-{name}.bin").read_bytes().split(b"\n")
    return {c: line for c, line in zip(CHARS, lines) if line != b"&#%d;" % c}


def unwritten(where):
    """The codes that no character is written as."""
    for name, (leads, trails) in PAIRS.items():
        known = set(written(where, name).values())
        for code in [bytes([b]) for b in range(0x80, 0x100)] + [bytes(p) for p in itertools.product(leads, trails)]:
            if code not in known:
                yield name, code


def read(where):
    asks = []
    for i, (name, code) in enumerate(unwritten(where)):
        # A character that can't be the second half of a pair follows.
        document(where, f"{i}.xml", name, b"[" + code + b"\n]")
        asks.append(f'<f k="{i}" h="{i}.xml"/>')
    (where / "ask.xml").write_text("<q>" + "".join(asks) + "</q>")
    print(len(asks), "documents")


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
    return "\\u{%x}" % c if not plain or c == 0xFFFD else "\\\\" if c == 0x5C else chr(c)


def table(where):
    known = {line.split(" ")[0] for line in (where / "names.txt").read_text().split("\n") if line.endswith(" yes")}
    answers = (where / "answers.txt").read_bytes().decode("utf-8").split("\n")
    reads = {name: {} for name in NAMES}
    lines = iter(answers)
    for i, (name, code) in enumerate(unwritten(where)):
        first = next(lines)
        assert first.startswith(f"{i} "), (i, first)
        text = first[len(f"{i} ") :]
        if text:
            assert next(lines) == "]"
            assert len(text) <= 2, (name, code, text)
            reads[name][int.from_bytes(code, "big")] = ord(text[1:] or "\0")
    out = []
    number = lambda b: int.from_bytes(b, "big")
    for name, names in NAMES.items():
        good = [n for n in names.split() if n in known]
        assert good[0] == name
        codes, writes = {}, []
        chars = written(where, name)
        four = []
        for c, code in chars.items():
            if len(code) == 4:
                at = (((code[0] - 0x81) * 10 + code[1] - 0x30) * 126 + code[2] - 0x81) * 10 + code[3] - 0x30
                if four and (four[-1][0] + four[-1][2], four[-1][1] + four[-1][2]) == (c, at):
                    four[-1][2] += 1
                else:
                    four.append([c, at, 1])
            elif number(code) in codes:
                # The later one is what the code is read as, as the round trip of the document showed.
                writes.append((codes[number(code)], number(code)))
                codes[number(code)] = c
            else:
                codes[number(code)] = c
        print(name, len(codes), "reads", len(reads[name]), "writes", writes, "four", len(four), *(set(names.split()) - known))
        quoted = ", ".join(f'"{n}"' for n in good)
        text = "".join(f'        (0x{code:04X}, "{"".join(map(show, chars))}"),\n' for code, chars in runs(codes))
        both = lambda pairs: ", ".join(f"(0x{a:04X}, 0x{b:04X})" for a, b in pairs)
        fours = "".join(
            "        " + ", ".join(f"(0x{a:04X}, {b}, {n})" for a, b, n in four[i : i + 5]) + ",\n" for i in range(0, len(four), 5)
        )
        out.append(
            f"    Wide {{\n        names: &[{quoted}],\n        runs: &[\n{text}        ],\n"
            f"        reads: &[{both(sorted(reads[name].items()))}],\n        writes: &[{both(writes)}],\n        four: &[\n{fours}        ],\n    }},\n"
        )
    here = pathlib.Path(__file__).resolve().parents[4]
    (here / "crates/safexslt/src/parse/wide_tables.rs").write_text(HEAD + "".join(out) + "];\n", encoding="utf-8", newline="\n")


HEAD = '''//! GENERATED by `docs/generators/charsets/gen_wide.py`: do not edit by hand.
//!
//! The Chinese and Korean charsets that the real xsltproc reads and writes on Linux, where libxml2 asks the
//! iconv of the system. Every entry was found by letting that program write every character and read every pair
//! of bytes.

/// A charset whose bytes below 0x80 are ASCII and whose other characters have one, two or four bytes.
pub struct Wide {
    /// The names it is known by, in lower case. The first one is for messages.
    pub names: &'static [&'static str],
    /// Codes that follow each other: the first one and the characters. U+FFFD is a code without one.
    pub runs: &'static [(u16, &'static str)],
    /// Codes that are read as a character, which is written in another way. 0 is no character at all.
    pub reads: &'static [(u16, u16)],
    /// Characters that are written with the code of another one.
    pub writes: &'static [(u16, u16)],
    /// Characters with four bytes: the first one, its number among the codes with four bytes, how many.
    pub four: &'static [(u16, u16, u16)],
}

/// All of them.
#[rustfmt::skip]
pub static WIDE: &[Wide] = &[
'''
{"write": write, "read": read, "table": table}[sys.argv[1]](pathlib.Path(sys.argv[2]))
