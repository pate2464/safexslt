<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- the EVAL half of the XPointer raises. `XptrHost::eval_body` swallowed every evaluation failure, so a body
     that COMPILES and then fails printed NOTHING while libxml2 raises through `xmlXPathErr`
     (xpath-2.11.9.c:704-756) from inside `xmlXPathCompOpEval`. Every count below is 0 or 1 on BOTH sides, so
     the gap is stderr only and this case is checked with difftest.py's messages flag.

     The raise offset is the whole BODY: at EVAL time `ctxt->cur` sits on the
     body's NUL (the trailing-character check at :12035 already ran), so
     `int1 == strlen(str1)` and error.c:430-442's dump block is OFF — one bare
     line, whatever the body's length. The task's own citation, xpath.c:11346,
     is the CHECKNS-gated COMPILE site and is unreachable here: CHECKNS is only
     ever set by schematron.c:657. The real site is :12010-12015. -->

<!-- `u` UNbound in the fresh XPointer context -> XPATH_UNDEF_PREFIX_ERROR
     (:12014) -> ONE line, and the cascade STOPS (:1126-1128) so whatever
     follows never runs. -->
<a><xsl:value-of select="count(document('target.xml#xpointer(//u:p)'))"/></a>
<!-- A prefix bound by the cascade's OWN `xmlns()` part -> no raise, the part
     selects nothing and the cascade ends -> 0. -->
<b><xsl:value-of select="count(document('target.xml#xmlns(t=urn:t)xpointer(//t:p)'))"/></b>
<!-- An unknown function: libxml2 prints its DEBUG line FIRST
     (:13182-13184) and THEN raises XPATH_UNKNOWN_FUNC_ERROR (:13189). -->
<c><xsl:value-of select="count(document('target.xml#xpointer(nosuchfn())'))"/></c>
<!-- A prefixed function whose prefix is unbound: the DEBUG line (:13172-13174)
     and NO XPath raise — `ctxt->error` is set directly (:13175), so the cascade
     still stops. -->
<d><xsl:value-of select="count(document('target.xml#xpointer(u:f())'))"/></d>
<!-- A variable the fresh context has no value for -> XPATH_UNDEF_VARIABLE_ERROR
     (:13113) -> ONE line. -->
<e><xsl:value-of select="count(document('target.xml#xpointer($x)'))"/></e>
<!-- ORDER: an unknown scheme does NOT break the cascade (:1126-1128), so its
     `parser error :` line comes FIRST and the eval raise SECOND. The eval raise
     has to go through the cascade's OWN sink to land there. -->
<f><xsl:value-of select="count(document('target.xml#foo(bar)xpointer(//u:p)'))"/></f>
<!-- A part that WINS ends the cascade before the failing part, so NOTHING is
     printed. -->
<g><xsl:value-of select="count(document('target.xml#xpointer(//p[1])xpointer(//u:p)'))"/></g>
<!-- The prefix fails inside a PREDICATE — still :12014, still ONE line. -->
<h><xsl:value-of select="count(document('target.xml#xpointer(/root/a[not(//u:p)])'))"/></h>
<!-- A body that evaluates to a NON-node-set is not an error: the cascade cleans
     the stack up (:1152-1165) and continues -> 0, and `xmlXPtrEval`'s two
     `parser error :` tail lines (:1372-1407) do NOT fire because `ctxt->value`
     is NULL by then. -->
<i><xsl:value-of select="count(document('target.xml#xpointer(string-length(/root/a))'))"/></i>
</out>
</xsl:template>
</xsl:stylesheet>