<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- (probe S6): the stop inside `eval_globals`. g0's RTF body logs `GMSG` through the transform error
       handler and then sets XSLT_STATE_STOPPED (xsltutils.c:519-528), so the TEMPLATE never runs —
       CHECK_STOPPED in `xsltApplyOneTemplate` (transform.c:3324) skips it — and the rejected uri is never
       logged. The oracle's log is `[0] GMSG` alone, so it reports `GMSG`. The rejection in the template is
       what makes this case discriminating: had the template run, its parse record would win instead. Both
       sides must fail. -->
  <xsl:variable name="g0"><xsl:message terminate="yes">GMSG</xsl:message></xsl:variable>
  <xsl:template match="/">
    <out><xsl:copy-of select="document('da ta1.xml')"/></out>
  </xsl:template>
</xsl:stylesheet>