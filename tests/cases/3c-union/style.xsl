<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- the `|`-union streamability rule, ORACLE-VERIFIED.

     `xmlParseURI` rejects a LITERAL '|', but `%7C` IS a pchar: ISA_PCT_ENCODED is '%'+2 hex digits
     (:173-175), so xmlParse3986Fragment (:266-283) accepts it and unescapes it to a real '|' before
     xmlXPtrEval. -->

<!-- a: a FLAGLESS union (`foo|bar`) stream-compiles, so comp->stream stays set
     and `//p[1]` re-runs IT instead of its own body -> EMPTY -> 0. Had the union
     been called non-streamable, `foo|bar` would select nothing, the cascade
     would continue and `//p[1]` would win -> 2. -->
<a><xsl:value-of select="count(document('target.xml#xpointer(foo%7Cbar)xpointer(//p[1])'))"/></a>
<!-- b: MIXED root against current (.//p) KILLS streamability (pattern-2.11.9.c:
     2395-2405), so `//p[1]` is not skipped — but part 1 is the union itself and
     it is non-empty, so it WINS: the two <p> elements -> 2. -->
<b><xsl:value-of select="count(document('target.xml#xpointer(/nope%7C.//p)xpointer(//p[1])'))"/></b>
<!-- c: a TRAILING '|' yields NO last alternative — xmlPatterncompile's loop
     tests `*or != 0` after `or++` (:2354, :2414), so `/test|` compiles as just
     `/test`, stream-compiles, and the document element wins -> 1. Splitting on
     '|' and rejecting the empty tail gave 0. -->
<c><xsl:value-of select="count(document('target.xml#xpointer(/test%7C)xpointer(//p[1])'))"/></c>
<!-- d: same trailing '|' but with a blank before it — xmlCompilePathPattern
     skips trailing blanks (:1301), so `/test ` still compiles -> 1. -->
<d><xsl:value-of select="count(document('target.xml#xpointer(/test%20%7C)xpointer(//p[1])'))"/></d>
<!-- e: a flagless union WITH a winner — part 1 selects <test> and wins before
     the sticky flag can matter -> 1. -->
<e><xsl:value-of select="count(document('target.xml#xpointer(test%7Cnope)xpointer(//p[1])'))"/></e>
<!-- f: ROOT|ROOT (`/nope|//p`) does not mix either, so it stream-compiles; part
     1 wins with both <p> elements -> 2. -->
<f><xsl:value-of select="count(document('target.xml#xpointer(/nope%7C//p)xpointer(//p[1])'))"/></f>
<!-- g: an EMPTY alternative in the MIDDLE (`foo||bar`) is still compiled and
     xmlCompilePathPattern("") fails, so the union is NOT streamable; `foo||bar`
     then fails as XPath, the cascade STOPS and `//p[1]` never runs -> 0. -->
<g><xsl:value-of select="count(document('target.xml#xpointer(foo%7C%7Cbar)xpointer(//p[1])'))"/></g>
<!-- h: the PATH is percent-unescaped too — `%67` -> 'g' resolves tar%67et.xml
     as target.xml -> 1. Without the unescape the file is missing and the whole
     transform fails. -->
<h><xsl:value-of select="count(document('tar%67et.xml#xpointer(/test)'))"/></h>
</out>
</xsl:template>
</xsl:stylesheet>