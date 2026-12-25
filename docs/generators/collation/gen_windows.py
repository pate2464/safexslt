"""Writes crates/safexslt/src/collate/windows.rs: how `xsl:sort` with a language orders symbols on Windows.

Everything is read off the real xsltproc (third_party/capi/bin), which is asked to sort short words
such as `a+b`. Run from the root: uv run --project harness python docs/generators/collation/gen_windows.py
"""

import subprocess
import tempfile
import unicodedata
from pathlib import Path
from string import ascii_lowercase, ascii_uppercase
from xml.sax.saxutils import escape

JUDGE = Path("third_party/capi/bin/xsltproc.exe").resolve()
OUT = Path("crates/safexslt/src/collate/windows.rs")
SHEET = """<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="text" encoding="UTF-8"/><xsl:template match="/"><xsl:for-each select="d/g">
<xsl:variable name="l" select="@l"/><xsl:for-each select="i"><xsl:sort lang="{$l}"/><xsl:value-of select="."/>
<xsl:text>&#9;</xsl:text></xsl:for-each><xsl:text>&#10;</xsl:text></xsl:for-each></xsl:template></xsl:stylesheet>"""
# What stands before a symbol: it counts differently from the last one, or not at all differently.
NEXT, TIE = "\1", "\2"
RANGES = [(0x20, 0x3400), (0xFE30, 0xFE70), (0xFF00, 0xFFF0)]
LONG_CODES = """arn bem bez brx ccp ceb cgg chr ckb dav dje doi dsb dua dyo ebu ewo fil fur gsw guz haw hsb ibb jgo
jmc kab kam kde kea khq kkj kln kok ksb ksf ksh kpe lag lkt lrc luo luy mai mas mer mfe mgh mgo mni moh mua mzn naq nds
nmg nnh nqo nso nus nyn pap prg prs quc quz rof rwk sah saq sat sbp seh ses shi sma smj smn sms ssy syr teo tig twq tzm
vai vun wae wal xog yav zgh""".split()


def ordered(groups):
    """The words of each (language, words) group, in the order of the real program."""
    with tempfile.TemporaryDirectory() as folder:
        sheet, data = Path(folder, "s.xsl"), Path(folder, "i.xml")
        sheet.write_text(SHEET, encoding="utf-8")
        rows = (f'<g l="{lang}">' + "".join(f"<i>{escape(w)}</i>" for w in words) + "</g>" for lang, words in groups)
        data.write_text("<d>" + "".join(rows) + "</d>", encoding="utf-8")
        run = subprocess.run([JUDGE, sheet, data], capture_output=True, stdin=subprocess.DEVNULL, check=True)
    return [line.split("\t")[:-1] for line in run.stdout.decode("utf-8").replace("\r\n", "\n").split("\n")[:-1]]


def symbols():
    """(classes from first to last, characters compared last, characters without any weight, fractions)."""
    chars = [chr(c) for a, b in RANGES for c in range(a, b)]
    # Not the accents, which change the letter in front, and no control characters.
    chars = [c for c in chars if unicodedata.category(c)[0] != "M" and unicodedata.category(c) not in ("Cc", "Cn", "Co")]
    marks = ["ab", "a0b", "a0zz", "a1b"]
    words = [f"a{c}b" for c in chars] + marks
    first, second = ordered([("en", words), ("en", words[::-1])])
    place = [{w: i for i, w in enumerate(row)} for row in (first, second)]
    digit, plain = first.index("a0b"), first.index("ab")

    def same(x, y):
        return (place[0][x] < place[0][y]) != (place[1][x] < place[1][y])

    ignored = [c for c in chars if same(f"a{c}b", "ab")]
    # Two texts that are the same up to a late character: it can't change what follows.
    behind = [w[1] for w in first[plain:] if w not in marks and w[1] not in ignored]
    asked = ordered([("en", [f"a{c}a", "ab"]) for c in behind])
    late = [c for c, row in zip(behind, asked) if row[1] == "ab"]
    fractions = [w[1] for w in first[first.index("a0zz") + 1 : first.index("a1b")]]
    front = first[:digit]
    pairs = list(zip(front, front[1:]))
    asked = ordered([("en", [x[:2] + "c", y]) for x, y in pairs])
    text = front[0][1]
    for (x, y), row in zip(pairs, asked):
        # The second word comes first if only its last letter counts.
        mark = (TIE if same(x, y) else "") if row[0] == y else NEXT
        text += mark + y[1]
    # The line ends would get lost in the answers here; asked separately, they stand behind the spaces.
    text = text.replace(NEXT + "\xa0" + NEXT, "".join(NEXT + c for c in "\xa0\t\n\r") + NEXT, 1)
    return text, "".join(late), "".join(ignored), "".join(fractions)


def languages():
    """(languages that need no country, language and country pairs)."""
    all_codes = [a + b for a in ascii_lowercase for b in ascii_lowercase] + LONG_CODES
    known = lambda groups: [g[0] for g, row in zip(groups, ordered(groups)) if row == ["a", "B"]]
    alone = known([(lang, ["B", "a"]) for lang in all_codes])
    countries = [a + b for a in ascii_uppercase for b in ascii_uppercase]
    return alone, known([(f"{l}-{c}", ["B", "a"]) for l in all_codes if l not in alone for c in countries])


def literal(text):
    out = text.replace("\\", "\\\\").replace('"', '\\"')
    return "".join(c if c == " " or unicodedata.category(c)[0] not in "ZC" else f"\\u{{{ord(c):x}}}" for c in out)


classes, late, ignored, fractions = symbols()
alone, pairs = languages()
OUT.write_text(
    f"""//! How Windows orders symbols, and its languages (GENERATED, do not edit by hand).
//!
//! `docs/generators/collation/gen_windows.py` makes this file by asking the real program to
//! sort words such as `a+b` with a language.

/// The symbols that count like letters, all of them before the digits. `\\u{{1}}` starts
/// the next one; what follows without it differs only like an accent, and behind `\\u{{2}}` not at all.
#[rustfmt::skip]
pub(super) const SYMBOLS: &str = "{literal(classes)}";

/// The characters that only count if two texts are the same without them.
#[rustfmt::skip]
pub(super) const LATE: &str = "{literal(late)}";

/// The characters that never count.
#[rustfmt::skip]
pub(super) const IGNORED: &str = "{literal(ignored)}";

/// The numbers between 0 and 1, which come behind every text that starts with a 0 in their place.
#[rustfmt::skip]
pub(super) const FRACTIONS: &str = "{literal(fractions)}";

/// The languages that are known without a country.
#[rustfmt::skip]
pub(super) const LANGUAGES: &str = "{' '.join(alone)}";

/// The languages that are known with one of these countries only.
#[rustfmt::skip]
pub(super) const WITH_COUNTRY: &str = "{' '.join(pairs)}";
""",
    encoding="utf-8",
    newline="\n",
)
