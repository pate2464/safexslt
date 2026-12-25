<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- (a) — the sort cap's context line names the `xsl:sort` element, NOT the instruction `ctxt->inst` names.

     transform.c:5523-5528 (`xsltForEach`) raises `xsltTransformError(ctxt, NULL, curInst, "The number of
     xsl:sort instructions exceeds the maximum (%d) allowed by this processor.\n", XSLT_MAX_SORT)` — `curInst`
     is the 16th `xsl:sort` element ITSELF, and the arm `goto error` WITHOUT setting `ctxt->state`, so the
     state stays ERROR and rc is 9 (xsltproc.c:391-392).

     (a): the arm is a log entry now, so the run arm prints the pair under that context line.

     Judge: rc 9, empty stdout, and the two lines below BYTE-MATCH on stderr. -->
<xsl:template match="/"><xsl:for-each select="/doc/a"><xsl:sort select="."/><xsl:sort select="."/><xsl:sort select="."/><xsl:sort select="."/><xsl:sort select="."/><xsl:sort select="."/><xsl:sort select="."/><xsl:sort select="."/><xsl:sort select="."/><xsl:sort select="."/><xsl:sort select="."/><xsl:sort select="."/><xsl:sort select="."/><xsl:sort select="."/><xsl:sort select="."/><xsl:sort select="."/><li/></xsl:for-each></xsl:template>

</xsl:stylesheet>