<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- the OTHER raiser of the same state. g0's terminate writes GMSG through the transform error handler and
       then sets XSLT_STATE_STOPPED (xsltutils.c:527-528); g1's RTF body is SKIPPED by CHECK_STOPPED, so the
       oracle's log is `[0] GMSG` ALONE and it reports GMSG. The skip must also count as a SUCCESS (libxslt's
       container was already created, variables.c:1201, and is simply empty) — counting it as a failure would
       take a second seq and report the synthetic stop instead. Both sides must fail. -->
  <xsl:variable name="g0"><xsl:message terminate="yes">GMSG</xsl:message></xsl:variable>
  <xsl:variable name="g1"><xsl:message>MSG1</xsl:message></xsl:variable>
  <xsl:template match="/">
    <out/>
  </xsl:template>
</xsl:stylesheet>