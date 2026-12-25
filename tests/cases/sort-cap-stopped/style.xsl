<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- the 16th xsl:sort under xsl:apply-templates is a libxslt STOPPED site that ALSO logs.
       transform.c:5054-5060: `xsltTransformError(ctxt, NULL, cur, "The number (%d) of xsl:sort instructions
       exceeds the maximum allowed by this processor's settings.\n", nbsorts); ctxt->state =
       XSLT_STATE_STOPPED; break;` (XSLT_MAX_SORT = 15, xsltInternals.h:208, so the 16th fires with nbsorts ==
       15). Before this step ours raised `Runtime` (rc 9) with no state; it now raises `Stopped` with
       libxslt's own text → rc 10 (xsltproc.c:393-394) + `no result for %s` (:403-405). Both sides must FAIL.
       The xsl:for-each twin (:5523-5528) deliberately does NOT stop (`goto error` without touching the state)
       and keeps a DIFFERENT text — locked by `sixteen_sorts_fail_with_libxlts_two_different_states`. -->
  <xsl:template match="/">
    <out>
      <xsl:apply-templates select="root/item">
        <xsl:sort select="."/>
        <xsl:sort select="."/>
        <xsl:sort select="."/>
        <xsl:sort select="."/>
        <xsl:sort select="."/>
        <xsl:sort select="."/>
        <xsl:sort select="."/>
        <xsl:sort select="."/>
        <xsl:sort select="."/>
        <xsl:sort select="."/>
        <xsl:sort select="."/>
        <xsl:sort select="."/>
        <xsl:sort select="."/>
        <xsl:sort select="."/>
        <xsl:sort select="."/>
        <xsl:sort select="."/>
      </xsl:apply-templates>
    </out>
  </xsl:template>
  <xsl:template match="item">
    <r><xsl:value-of select="."/></r>
  </xsl:template>
</xsl:stylesheet>