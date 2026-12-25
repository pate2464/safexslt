"""Build crates/safexslt/src/parse/charset_tables.rs by asking the real xsltproc on Linux.

    python gen_charsets.py files <dir>              documents, one for each byte, and ask.xsl
    (real) ask.xsl ask.xml > <dir>/answers.txt      the real program reads them all
    python gen_charsets.py table <dir>              write the Rust file, and the questions about marks
    (real) ask.xsl askp.xml > <dir>/answersp.txt    letters followed by marks, which two charsets combine
    (real) outs.xsl chars.xml                       writes characters in those two: o-<name>.bin
    python gen_charsets.py table <dir>              again, now with the answers

Nothing is taken from the sources or tables of an iconv: every entry is what the program printed.
"""
import pathlib
import sys
import unicodedata

# The first name labels the charset. The others are candidates, which are only kept when the program knows them.
CHARSETS = """
windows-1250 cp1250 ms-ee
windows-1251 cp1251 ms-cyrl windows_1251
windows-1252 cp1252 ms-ansi windows_1252 x-cp1252
windows-1253 cp1253 ms-greek
windows-1254 cp1254 ms-turk
windows-1255 cp1255 ms-hebr
windows-1256 cp1256 ms-arab
windows-1257 cp1257 winbaltrim
windows-1258 cp1258
windows-874 cp874 ibm874 874
iso-8859-2 iso8859-2 iso88592 iso_8859-2 iso_8859-2:1987 iso-ir-101 latin2 l2 csisolatin2
iso-8859-3 iso8859-3 iso88593 iso_8859-3 iso_8859-3:1988 iso-ir-109 latin3 l3 csisolatin3
iso-8859-4 iso8859-4 iso88594 iso_8859-4 iso_8859-4:1988 iso-ir-110 latin4 l4 csisolatin4
iso-8859-5 iso8859-5 iso88595 iso_8859-5 iso_8859-5:1988 iso-ir-144 cyrillic csisolatincyrillic
iso-8859-6 iso8859-6 iso88596 iso_8859-6 iso_8859-6:1987 iso-ir-127 arabic asmo-708 ecma-114 csisolatinarabic
iso-8859-7 iso8859-7 iso88597 iso_8859-7 iso_8859-7:1987 iso_8859-7:2003 iso-ir-126 greek greek8 ecma-118 elot_928 csisolatingreek
iso-8859-8 iso8859-8 iso88598 iso_8859-8 iso_8859-8:1988 iso-ir-138 hebrew csisolatinhebrew
iso-8859-9 iso8859-9 iso88599 iso_8859-9 iso_8859-9:1989 iso-ir-148 latin5 l5 csisolatin5
iso-8859-10 iso8859-10 iso885910 iso_8859-10 iso_8859-10:1992 iso-ir-157 latin6 l6 csisolatin6
iso-8859-11 iso8859-11 iso885911
tis-620 tis620 tis620-0 tis620.2529-1 tis620.2533-0 iso-ir-166
iso-8859-13 iso8859-13 iso885913 iso_8859-13 iso-ir-179 latin7 l7 baltic
iso-8859-14 iso8859-14 iso885914 iso_8859-14 iso_8859-14:1998 iso-ir-199 latin8 l8 iso-celtic
iso-8859-15 iso8859-15 iso885915 iso_8859-15 iso_8859-15:1998 iso-ir-203 latin-9 latin9 l9
iso-8859-16 iso8859-16 iso885916 iso_8859-16 iso_8859-16:2001 iso-ir-226 latin10 l10
koi8-r koi8r cskoi8r
koi8-u koi8u
koi8-ru
koi8-t
macintosh mac macroman csmacintosh
mac-cyrillic maccyrillic
mac-uk macukraine
mac-is
mac-centraleurope maccentraleurope
cp437 ibm437 437 cspc8codepage437
cp737 ibm737
cp775 ibm775 cspc775baltic
cp850 ibm850 850 cspc850multilingual
cp852 ibm852 852 cspcp852
cp855 ibm855 855 csibm855
cp857 ibm857 857 csibm857
cp858 ibm858
cp860 ibm860 860 csibm860
cp861 ibm861 861 cp-is csibm861
cp862 ibm862 862 cspc862latinhebrew
cp863 ibm863 863 csibm863
cp864 ibm864 864 csibm864
cp865 ibm865 865 csibm865
cp866 ibm866 866 csibm866
cp869 ibm869 869 cp-gr csibm869
cp1125
hp-roman8 roman8 r8 cshproman8
armscii-8
georgian-ps
georgian-academy
pt154 ptcp154 cp154
rk1048 strk1048-2002
"""
SETS = [line.split() for line in CHARSETS.split("\n") if line.strip()]
ASCII = "".join(map(chr, range(0x20, 0x7F)))
XSL = """<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:output method="text" encoding="UTF-8"/>
<xsl:template match="/"><xsl:for-each select="//f"><xsl:value-of select="concat(@k,' ')"/><xsl:value-of select="document(@h)/a"/><xsl:text>&#10;</xsl:text></xsl:for-each></xsl:template></xsl:stylesheet>"""


def files(where):
    asks = []

    def ask(key, name, body):
        path = f"{len(asks)}.xml"
        (where / path).write_bytes(b'<?xml version="1.0" encoding="' + name.encode() + b'"?><a>' + body + b"</a>")
        asks.append(f'<f k="{key}" h="{path}"/>')

    plain = ASCII.replace("&", "&amp;").replace("<", "&lt;").encode()
    for number, names in enumerate(SETS):
        for i, name in enumerate(names):
            ask(f"n{number}.{i}", name, plain)
        for byte in range(0x80, 0x100):
            ask(f"b{number}.{byte}", names[0], b"[" + bytes([byte]) + b"]")
    (where / "ask.xml").write_text("<q>" + "\n".join(asks) + "</q>")
    (where / "ask.xsl").write_text(XSL)
    print(len(asks), "documents")


MARKED = ["windows-1255", "windows-1258"]
# Every character that could be written as a letter and a mark.
WRITTEN = [c for c in [*range(0xA0, 0x700), *range(0x1E00, 0x2660), *range(0xFB00, 0xFB50)] if c not in range(0x2028, 0x202A)]


def marks_and_lines(name, high):
    """The lines of the question about marks: a letter, one or two marks."""
    defined = [0x80 + i for i, c in enumerate(high) if c]
    marks = [b for b in defined if unicodedata.category(chr(high[b - 0x80])) == "Mn"]
    letters = [b for b in range(0x21, 0x7F) if b not in b"<&"] + defined
    lines = [bytes([a, m]) for a in letters for m in marks]
    if name == "windows-1255":
        lines += [bytes([a, m, k]) for a in range(0xE0, 0xFB) for m in marks for k in marks]
    return lines


def ask_marks(where, tables):
    for name in MARKED:
        body = b"\n".join(marks_and_lines(name, tables[name]))
        (where / f"p_{name}.xml").write_bytes(b'<?xml version="1.0" encoding="' + name.encode() + b'"?><a>' + body + b"</a>")
    (where / "askp.xml").write_text("<q>" + "".join(f'<f k="{n}" h="p_{n}.xml"/>' for n in MARKED) + "</q>")
    (where / "chars.xml").write_text("<a>" + "".join(chr(c) + "\n" for c in WRITTEN) + "</a>", encoding="utf-8", newline="\n")
    documents = "".join(
        f'<e:document href="{(where / f"o-{n}.bin").as_posix()}" method="text" encoding="{n}"><xsl:value-of select="a"/></e:document>'
        for n in MARKED
    )
    (where / "outs.xsl").write_text(
        '<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:e="http://exslt.org/common" '
        f'extension-element-prefixes="e"><xsl:template match="/">{documents}</xsl:template></xsl:stylesheet>'
    )


def combine(pairs, chars):
    """The reader's rule: a letter waits for the next character and may become one with it."""
    out = []
    for c in chars:
        if out and (out[-1], c) in pairs:
            out[-1] = pairs[out[-1], c]
        else:
            out.append(c)
    return out


def joined(where, name, high):
    """The pairs that become one character, checked with every line of the answer."""
    text = (where / "answersp.txt").read_bytes().decode("utf-8")
    text = text.split(name + " ", 1)[1].split("\nwindows-", 1)[0]
    lines = marks_and_lines(name, high)
    answers = text.split("\n")[: len(lines)]
    chars = lambda line: [b if b < 0x80 else high[b - 0x80] for b in line]
    pairs = {}
    for line, answer in sorted(zip(lines, answers), key=lambda both: len(both[0])):
        if len(answer) == 1:
            *_, last = chars(line)
            before = combine(pairs, chars(line[:-1]))
            assert len(before) == 1
            pairs[before[0], last] = ord(answer)
    wrong = [line for line, answer in zip(lines, answers) if combine(pairs, chars(line)) != [ord(c) for c in answer]]
    assert not wrong, (name, len(wrong), wrong[:5])
    return pairs


def split(where, name, high):
    """The characters that are written as a letter and marks."""
    lines = (where / f"o-{name}.bin").read_bytes().split(b"\n")
    found = {}
    for c, line in zip(WRITTEN, lines):
        if c not in high and line != b"&#%d;" % c:
            found[c] = line
    return found


def wrap(items):
    items = list(items)
    rows = ["            " + ", ".join(items[i : i + 4]) + ",\n" for i in range(0, len(items), 4)]
    return "\n" + "".join(rows) + "        " if rows else ""


def table(where):
    tables = {}
    answers = {}
    for line in (where / "answers.txt").read_bytes().decode("utf-8").split("\n"):
        key, _, text = line.partition(" ")
        answers[key] = text
    out = []
    for number, names in enumerate(SETS):
        known = [name for i, name in enumerate(names) if answers.get(f"n{number}.{i}") == ASCII]
        if names[0] not in known:
            print("left out:", names[0], ascii(answers.get(f"n{number}.0")))
            continue
        high = []
        for byte in range(0x80, 0x100):
            text = answers.get(f"b{number}.{byte}", "")
            # The two brackets show whether it is one character; an unknown byte stops the document.
            char = text[1:-1] if text[:1] == "[" and text[-1:] == "]" else ""
            assert len(char) <= 1 and (not char or ord(char) < 0x10000), (names[0], byte, text)
            high.append(ord(char) if char else 0)
        missing = [name for name in names if name not in known]
        print(names[0], "unknown bytes:", high.count(0), "unknown names:", *missing)
        rows = ["        " + ", ".join(f"0x{c:04X}" for c in high[i : i + 8]) + "," for i in range(0, 128, 8)]
        quoted = ", ".join(f'"{name}"' for name in known)
        tables[names[0]] = high
        pairs = found = {}
        if names[0] in MARKED and (where / "answersp.txt").exists():
            pairs, found = joined(where, names[0], high), split(where, names[0], high)
        joins = wrap(f"(0x{a:04X}, 0x{b:04X}, 0x{c:04X})" for (a, b), c in sorted(pairs.items()))
        splits = wrap(f"(0x{c:04X}, &[" + ", ".join(f"0x{b:02X}" for b in line) + "])" for c, line in sorted(found.items()))
        out.append(f"    Charset {{\n        names: &[{quoted}],\n        high: [\n" + "\n".join(rows) + f"\n        ],\n        joined: &[{joins}],\n        split: &[{splits}],\n    }},")
    ask_marks(where, tables)
    here = pathlib.Path(__file__).resolve().parents[4]
    (here / "crates/safexslt/src/parse/charset_tables.rs").write_text(HEAD + "\n".join(out) + "\n];\n", encoding="utf-8", newline="\n")


HEAD = '''//! GENERATED by `docs/generators/charsets/gen_charsets.py`: do not edit by hand.
//!
//! The charsets with one byte for each character that the real xsltproc reads on Linux, where libxml2
//! asks the iconv of the system. Every entry was found by giving that program a document with the byte,
//! and every name by asking for it.

/// A charset whose bytes below 0x80 are ASCII.
pub struct Charset {
    /// The names it is known by, in lower case. The first one is for messages.
    pub names: &'static [&'static str],
    /// The characters of the bytes from 0x80. 0 is a byte without one.
    pub high: [u16; 128],
    /// A character and the mark after it that are read as one: both, then the one.
    pub joined: &'static [(u16, u16, u16)],
    /// The characters that are written as a letter and marks.
    pub split: &'static [(u16, &'static [u8])],
}

/// All of them.
#[rustfmt::skip]
pub static CHARSETS: &[Charset] = &[
'''
{"files": files, "table": table}[sys.argv[1]](pathlib.Path(sys.argv[2]))
