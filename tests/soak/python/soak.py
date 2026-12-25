"""Hours of work for the C library from Python: soak.py <seconds>.

Eight threads apply the stylesheets of tests/cases/soak-* and a few of this file through lxml: shared and freshly
compiled ones, with parameters, extension functions and elements, documents from a resolver, and errors. Every answer is
compared with tests/soak/expected (made by the real xsltproc) or with the text given here. A line of JSON every 5 seconds
says how many answers came and how many were wrong; the first wrong ones go to stderr. Exit code 0: none was wrong.
"""
import json
import random
import sys
import threading
import time
from pathlib import Path

from lxml import etree

TESTS = Path(__file__).resolve().parents[2]
CASES = {p.name: (TESTS / "soak/expected" / f"{p.name}.txt").read_bytes() for p in sorted((TESTS / "cases").glob("soak-*"))}
SHEET = ('<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:p="urn:python" extension-element-prefixes="p">'
         '<xsl:output omit-xml-declaration="yes"/>%s</xsl:stylesheet>')


def compiled(name: str) -> etree.XSLT:
    return etree.XSLT(etree.parse(str(TESTS / "cases" / name / "style.xsl")))


def source(name: str) -> etree._ElementTree:
    return etree.parse(str(TESTS / "cases" / name / "input.xml"))


SHARED = {name: compiled(name) for name in CASES}


def shared(rng: random.Random) -> tuple[bytes, bytes]:
    name = rng.choice(list(CASES))
    return bytes(SHARED[name](source(name))), CASES[name]


def fresh(rng: random.Random) -> tuple[bytes, bytes]:
    name = rng.choice(list(CASES))
    return bytes(compiled(name)(source(name))), CASES[name]


PARAMS = etree.XSLT(etree.XML(SHEET % '<xsl:param name="a"/><xsl:param name="b" select="7"/><xsl:template match="/"><o a="{$a}"><xsl:value-of select="$b * 2"/></o></xsl:template>'))


def params(rng: random.Random) -> tuple[bytes, bytes]:
    n = rng.randrange(1000)
    return bytes(PARAMS(etree.XML("<x/>"), a=etree.XSLT.strparam(f"it's {n}"), b=str(n))), f"""<o a="it's {n}">{n * 2}</o>\n""".encode()


class Twice(etree.XSLTExtension):
    def execute(self, context, self_node, input_node, output_parent):
        for _ in range(2):
            self.apply_templates(context, input_node[0], output_parent)


def extensions(rng: random.Random) -> tuple[bytes, bytes]:
    n = rng.randrange(1000)
    known = {("urn:python", "add"): lambda context, a, b: a + b, ("urn:python", "nodes"): lambda context, found: list(reversed(found)),
             ("urn:python", "twice"): Twice()}
    # xsl:for-each puts the returned nodes back into document order.
    style = etree.XSLT(etree.XML(SHEET % (
        '<xsl:template match="/x"><o sum="{p:add(number(@n), 1)}"><p:twice/><xsl:for-each select="p:nodes(*)"><xsl:value-of select="name()"/></xsl:for-each></o></xsl:template>'
        '<xsl:template match="a"><t/></xsl:template>')), extensions=known)
    return bytes(style(etree.XML(f'<x n="{n}"><a/><b/></x>'))), f'<o sum="{n + 1}"><t/><t/>ab</o>\n'.encode()


def failing_function(rng: random.Random) -> tuple[bytes, bytes]:
    def fail(context):
        raise KeyError("from Python")
    style = etree.XSLT(etree.XML(SHEET % '<xsl:template match="/"><o><xsl:value-of select="p:fail()"/></o></xsl:template>'), extensions={("urn:python", "fail"): fail})
    try:
        return bytes(style(etree.XML("<x/>"))), b"an exception"
    except KeyError as e:
        return str(e).encode(), b"'from Python'"


class Memory(etree.Resolver):
    def resolve(self, url, public_id, context):
        if url.startswith("mem:"):
            return self.resolve_string(f"<d>{url[4:]}</d>", context, base_url=url)
        return None


def resolver(rng: random.Random) -> tuple[bytes, bytes]:
    n = rng.randrange(1000)
    parser = etree.XMLParser()
    parser.resolvers.add(Memory())
    style = etree.XSLT(etree.XML(SHEET % f"""<xsl:template match="/"><o><xsl:copy-of select="document('mem:{n}')"/></o></xsl:template>""", parser))
    return bytes(style(etree.XML("<x/>", parser))), f"<o><d>{n}</d></o>\n".encode()


def broken(rng: random.Random) -> tuple[bytes, bytes]:
    body, error, text = rng.choice([
        ('<xsl:template match="/"><xsl:value-of/></xsl:template>', etree.XSLTParseError, "xsl:value-of : select is missing"),
        ('<xsl:template match="/"><xsl:value-of select="$none"/></xsl:template>', etree.XSLTApplyError, "XPath evaluation returned no result."),
        ('<xsl:template match="/"><xsl:message terminate="yes">stop here</xsl:message></xsl:template>', etree.XSLTApplyError, "stop here"),
    ])
    try:
        return bytes(etree.XSLT(etree.XML(SHEET % body))(etree.XML("<x/>"))), b"an error"
    except error as e:
        return str(e).encode(), text.encode()


JOBS = [shared, shared, shared, fresh, fresh, params, extensions, failing_function, resolver, broken]
lock = threading.Lock()
counts = {"done": 0, "wrong": 0}


def work(seed: int, end: float) -> None:
    rng = random.Random(seed)
    while time.monotonic() < end:
        job = rng.choice(JOBS)
        try:
            got, want = job(rng)
        except Exception as e:  # every kind of surprise is a wrong answer
            got, want = f"{type(e).__name__}: {e}".encode(), b"no exception"
        with lock:
            counts["done"] += 1
            if got != want:
                counts["wrong"] += 1
                if counts["wrong"] <= 20:
                    print(f"{job.__name__}: got {got[:600]!r}\n  instead of {want[:600]!r}", file=sys.stderr, flush=True)


def main() -> int:
    end = time.monotonic() + int(sys.argv[1])
    threads = [threading.Thread(target=work, args=(seed, end), daemon=True) for seed in range(8)]
    for t in threads:
        t.start()
    while any(t.is_alive() for t in threads):
        time.sleep(min(5, max(0.2, end - time.monotonic())))
        with lock:
            print(json.dumps(counts), flush=True)
    for t in threads:
        t.join()
    print(json.dumps(counts), flush=True)
    return 1 if counts["wrong"] else 0


if __name__ == "__main__":
    sys.exit(main())
