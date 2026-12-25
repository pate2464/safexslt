"""One-shot generator for crates/safexslt/src/parse/html/tables.rs.

Extracts htmlStartClose and html40EntitiesTable VERBATIM from libxml2 2.11.9
HTMLparser.c (the oracle's version). Run from the repo root:

    uv run python .probe/html/gen_tables.py
"""

import re

SRC = "third_party/release-src/libxml2-2.11.9/HTMLparser.c"
OUT = "crates/safexslt/src/parse/html/tables.rs"

lines = open(SRC, encoding="utf-8").read().splitlines()


def table_span(marker):
    start = next(i for i, l in enumerate(lines) if marker in l)
    end = next(i for i in range(start + 1, len(lines)) if lines[i] == "};")
    return start, end


# htmlStartClose: entries look like `    { "a", "a" },`
s0, s1 = table_span("htmlStartClose[] = {")
start_close = []
for l in lines[s0 + 1 : s1]:
    m = re.match(r'^\s*\{\s*"([^"]*)",\s*"([^"]*)"\s*\},?\s*$', l)
    if m:
        start_close.append((m.group(1), m.group(2)))

# html40EntitiesTable: entries look like `{ 34,\t"quot",\t"desc" },`
e0, e1 = table_span("html40EntitiesTable[] = {")
entities = []
for l in lines[e0 + 1 : e1]:
    m = re.match(r'^\{\s*(\d+),\s*"([^"]*)",', l)
    if m:
        entities.append((int(m.group(1)), m.group(2)))

# ---- sanity -------------------------------------------------------------
sc_names = set(start_close)
ent_names = [n for _, n in entities]
print(f"start_close entries: {len(start_close)} (unique pairs: {len(sc_names)})")
print(f"entity entries: {len(entities)} (unique names: {len(set(ent_names))})")
zero = [n for v, n in entities if v <= 0]
big = [(v, n) for v, n in entities if v > 0x10FFFF]
print(f"entities with value <= 0: {zero}")
print(f"entities above U+10FFFF: {big}")
assert not zero and not big
assert len(sc_names) == len(start_close), "duplicate start-close pairs"

HEADER = '''//! The HTML reader's data tables — extracted VERBATIM from
//! libxml2 2.11.9 `HTMLparser.c` (the oracle's libxml2; `third_party/libxml2/`
//! is 2.16 and its tables differ). One-shot generator: `.probe/html/
//! gen_tables.py` — this file is the source of truth from here on.
//!
//! * [`START_CLOSE`] — `htmlStartClose` (HTMLparser.c:1061-1311): the
//!   (old tag, new tag) pairs whose NEW start tag implicitly closes the
//!   element on top of the stack (`htmlCheckAutoClose` :1463, driven by
//!   `htmlAutoClose` :1554). The C `bsearch`es this sorted table; the pairs
//!   are unique, so a linear scan answers identically.
//! * [`END_PRIORITY`] — `htmlEndPriority` (HTMLparser.c:1365-1378): the
//!   end-tag priorities `htmlGetEndPriority` (:1428) reads; an unknown name
//!   gets the table's NULL-entry priority, 100.
//! * [`NO_CONTENT_ELEMENTS`] — `htmlNoContentElements` (HTMLparser.c:1320-1324):
//!   the two elements `htmlCheckParagraph` (:1706) implies a `<p>` inside.
//! * [`ENTITIES`] — `html40EntitiesTable` (HTMLparser.c:1771-2052): the
//!   predefined HTML entities `htmlEntityLookup` (:2086) resolves — a CASE-
//!   SENSITIVE linear scan, first match wins. The C struct's third field (the
//!   description string) is dropped; every value here is > 0 and <= U+10FFFF.
'''

with open(OUT, "w", encoding="utf-8", newline="\n") as f:
    f.write(HEADER)
    f.write("\n/// (old tag, new tag): the new tag's start implicitly closes `old`.\n")
    f.write("pub const START_CLOSE: &[(&str, &str)] = &[\n")
    for o, n in start_close:
        f.write(f'    ("{o}", "{n}"),\n')
    f.write("];\n")
    f.write("\n/// Element name -> end-tag priority (`htmlGetEndPriority`; unknown = 100).\n")
    f.write("pub const END_PRIORITY: &[(&str, i32)] = &[\n")
    for name, prio in [
        ("div", 150), ("td", 160), ("th", 160), ("tr", 170),
        ("thead", 180), ("tbody", 180), ("tfoot", 180), ("table", 190),
        ("head", 200), ("body", 200), ("html", 220),
    ]:
        f.write(f'    ("{name}", {prio}),\n')
    f.write("];\n")
    f.write("\n/// The elements `htmlCheckParagraph` implies a `<p>` inside.\n")
    f.write('pub const NO_CONTENT_ELEMENTS: &[&str] = &["html", "head"];\n')
    f.write("\n/// (unicode value, entity name) — `htmlEntityLookup` is CASE-SENSITIVE.\n")
    f.write("pub const ENTITIES: &[(u32, &str)] = &[\n")
    for v, n in entities:
        f.write(f"    ({v}, \"{n}\"),\n")
    f.write("];\n")

print(f"wrote {OUT}")