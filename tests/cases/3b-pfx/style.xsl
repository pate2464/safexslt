<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- a prefixed QName is NEVER stream-compiled from a document() fragment. The C's stream gate is `(ctxt ==
     NULL) || (ctxt->nsNr == 0) || (tmp[1] == ':')` (xpath-2.11.9.c:14063-14066) and nsNr is ALWAYS 0 here:
     libxslt builds the context with xmlXPathNewContext (functions.c:156, which memsets namespaces/nsNr —
     xpath-2.11.9.c:6103) and the xmlns() scheme registers through xmlXPathRegisterNs (:5093-5122), which
     writes to **ctxt->nsHash** and never to namespaces/nsNr. xmlXPathNsLookup falls back to the hash (:5156),
     so the EVALUATION sees the registration but xmlXPathTryStreamCompile (:14070-14083) sees nothing. `b` is
     the discriminator: with the old rule (counting the registrations) `//t:p` looked streamable, comp->stream
     stuck and `//p[1]` was never evaluated -> 0. The oracle says 1. probe11 P1-P7. -->

<!-- `u` UNbound -> the evaluation of `//u:p` FAILS -> the cascade stops
     (xpointer.c:1126-1128) -> 0, whatever follows. -->
<a><xsl:value-of select="count(document('target.xml#xmlns(t=urn:t)xpointer(//u:p)xpointer(//p[1])'))"/></a>
<!-- `t` BOUND but the stream gate still rejects ':' -> `//t:p` evaluates to an
     empty node-set, the cascade continues, `//p[1]` wins -> 1. -->
<b><xsl:value-of select="count(document('target.xml#xmlns(t=urn:t)xpointer(//t:p)xpointer(//p[1])'))"/></b>
<!-- No xmlns() at all: same unbound-prefix failure -> 0. -->
<c><xsl:value-of select="count(document('target.xml#xpointer(//u:p)xpointer(//p[1])'))"/></c>
<!-- `xml` resolves in the EVALUATOR (xmlXPathNsLookup:5141-5144), selects
     nothing, the cascade continues -> `//p[1]` wins -> 1. -->
<d><xsl:value-of select="count(document('target.xml#xmlns(t=urn:t)xpointer(//xml:p)xpointer(//p[1])'))"/></d>
<!-- The `prefix:*` namespace test with a bound prefix -> same -> 1. -->
<e><xsl:value-of select="count(document('target.xml#xmlns(t=urn:t)xpointer(//t:*)xpointer(//p[1])'))"/></e>
<!-- An unbound prefix FIRST kills the whole cascade, so the later STREAMABLE
     `/test` never gets to win -> 0. -->
<f><xsl:value-of select="count(document('target.xml#xmlns(t=urn:t)xpointer(//u:p)xpointer(/test)'))"/></f>
<!-- A `|` union cannot be probed here: xmlParseURI rejects '|' in a URI (uri-2.11.9.c:108-111 IS_UNWISE +
     :852), so the oracle raises "document() : failed to parse URI" and the transform fails. -->
</out>
</xsl:template>
</xsl:stylesheet>