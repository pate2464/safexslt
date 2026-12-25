<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- a uri `xmlParseURI` rejects is only LOGGED (xsltutils.c:770-772) and the walk CONTINUES, so an
       `xsl:message` placed AFTER it is the LAST entry in the oracle's error log — `xsltMessage` writes the
       content through the SAME handler `xsltTransformError` uses (xsltutils.c:501-504, 522), so
       `_error_log.last_error` is the message content, not the parse message. Both sides must fail. -->
  <xsl:template match="/">
    <out><xsl:copy-of select="document('da ta1.xml')"/><xsl:message>MSGTEXT</xsl:message></out>
  </xsl:template>
</xsl:stylesheet>