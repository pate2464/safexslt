<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<!-- WHICH error surfaces when an argument of a FAILING call is itself broken. libxml2's `XPATH_OP_FUNCTION`
     runs the ARGUMENT STEP first (xpath-2.11.9.c:13140-13145: `total += xmlXPathCompOpEval(ctxt,
     &comp->steps[op->ch1]); if (ctxt->error != XPATH_EXPRESSION_OK) break;`) and only THEN checks the
     parameter count (:13146-13159), resolves the prefix (:13170-13183) and looks the function up
     (:13181-13189). So the raise that surfaces is the ARGUMENT's, not the call's.

     We used to do the reverse: every built-in ran its own argument evaluation AFTER its arity check, and the
     two unknown-name arms never evaluated the arguments at all. -->

<!-- a/b: the two headline shapes. a is an UNKNOWN function whose argument is a
     broken call — the judge answers `last`'s arity error, we used to answer
     "Unregistered function". b is the mirror: a ZERO-arity call whose argument
     is unknown — the judge answers the unknown function, we used to answer the
     arity error. c is the same as a on the PREDICATE road. -->
<a><xsl:value-of select="count(document('target.xml#xpointer(nosuchfn(last(1,2)))'))"/></a>
<b><xsl:value-of select="count(document('target.xml#xpointer(last(nosuchfn(//a)))'))"/></b>
<c><xsl:value-of select="count(document('target.xml#xpointer(//a[nosuchfn(last(1,2))])'))"/></c>

<!-- d/e/f: an arity check that used to fire BEFORE the argument was ever
     evaluated — string() takes 0 or 1, translate() exactly 3, local-name() 0 or
     1 — so the call's own arity error never had a chance to surface. g/h are
     the ARITY-OK-with-a-broken-argument shape (count and concat accept the
     argument count), where the argument's raise is the ONLY raise. -->
<d><xsl:value-of select="count(document('target.xml#xpointer(string(nosuchfn(//a),1))'))"/></d>
<e><xsl:value-of select="count(document('target.xml#xpointer(translate(last(1,2),1,2))'))"/></e>
<f><xsl:value-of select="count(document('target.xml#xpointer(local-name(nosuchfn(//a),1))'))"/></f>
<g><xsl:value-of select="count(document('target.xml#xpointer(count(nosuchfn(//a)))'))"/></g>
<h><xsl:value-of select="count(document('target.xml#xpointer(concat(nosuchfn(//a),1))'))"/></h>

<!-- i/j/k: CONTROLS. i is an unknown function with a VALID argument — the
     unknown-function raise is right and must not change. j is a plain arity
     error with valid arguments. k is a valid body, so NOTHING is printed: a
     spurious line here would show up as a stderr difference. -->
<i><xsl:value-of select="count(document('target.xml#xpointer(nosuchfn(count(//a)))'))"/></i>
<j><xsl:value-of select="count(document('target.xml#xpointer(last(1,2))'))"/></j>
<k><xsl:value-of select="count(document('target.xml#xpointer(//a[last()])'))"/></k>
</out>
</xsl:template>
</xsl:stylesheet>