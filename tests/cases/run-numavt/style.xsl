<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- (a) — the log reaches the arm where the walk FINISHES Ok under a STOPPED state.

     `xsl:number/@format` is a RUNTIME AVT (templates.c:166,
     `xsltAttrTemplateValueProcessNode`): the expression fails, `ctxt->state`
     becomes STOPPED and the walk goes ON past the skipped chunk, so
     `apply_stylesheet`'s last arm answers — `transform.c:6171-6174` nulls the
     result for any non-OK state and xsltproc exits 10 (xsltproc.c:393-394).

     The SITE logs nothing (attrvt.c:390-399 skips the NULL chunk), but the
     variable-lookup hook already raised its pair DURING the evaluation
     (variables.c:2349-2358 + libxml2 2.11.9 xpath.c:13112 → :610), under the
     context line of the `xsl:number` element `ctxt->inst` names. Before this
     step that arm answered the EMPTY text and printed nothing but
     "no result for".

     Judge: rc 10, empty stdout, and the three lines below BYTE-MATCH on stderr. -->
<xsl:template match="/doc"><xsl:number format="{$nope}"/></xsl:template>

</xsl:stylesheet>