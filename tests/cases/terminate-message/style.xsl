<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- `xsl:message @terminate="yes"` sets `ctxt->state = XSLT_STATE_STOPPED` (xsltutils.c:527-528) and logs
       NO transform error, so the LAST thing in the oracle's error log is the message CONTENT it wrote just
       before (:522) — `_error_log.last_error` is `FATAL`. We used to report the synthetic `xsl:message :
       terminate`. Both sides must fail. -->
  <xsl:template match="/">
    <out><xsl:message terminate="yes">FATAL</xsl:message></out>
  </xsl:template>
</xsl:stylesheet>