<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- g0 is an ARITY error, so xsltEvalGlobalVariable sets XSLT_STATE_STOPPED (variables.c:1173). The walk
       CONTINUES (variables.c:1345-1353), but g1's RTF body goes through xsltApplyOneTemplate
       (variables.c:1222), whose first statement is CHECK_STOPPED (transform.c:3324) — so the body is SKIPPED
       and MSG1 is never logged. The oracle's log has NO message entry and it reports the global's failure.
       Both sides must fail. -->
  <xsl:variable name="g0" select="document()"/>
  <xsl:variable name="g1"><xsl:message>MSG1</xsl:message></xsl:variable>
  <xsl:template match="/">
    <out/>
  </xsl:template>
</xsl:stylesheet>