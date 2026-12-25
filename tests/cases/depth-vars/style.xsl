<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- the VARS guard as a LOG ENTRY.

     transform.c:3113-3122: `xsltTransformError(ctxt, NULL, list, …)` where `list`
     is `xsltApplyXSLTTemplate`'s template body, so the context line names the
     template's FIRST body node — here the leading `xsl:variable` — and the site
     then sets `XSLT_STATE_STOPPED`.

     Judge: rc 10, empty stdout, BYTE-MATCH on the context line and the message. -->
<xsl:template match="/"><xsl:variable name="a" select="1"/><xsl:variable name="b" select="2"/><xsl:call-template name="t"/></xsl:template>
<xsl:template name="t"><xsl:variable name="x" select="1"/><xsl:variable name="y" select="2"/><xsl:call-template name="t"/></xsl:template>

</xsl:stylesheet>