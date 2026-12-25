<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- (probe S4): a uri `xmlParseURI` rejects is only LOGGED and the walk CONTINUES, then `@terminate="yes"`
       logs the content and sets XSLT_STATE_STOPPED without an error of its own. Both sides must fail. -->
  <xsl:template match="/">
    <out><xsl:copy-of select="document('da ta1.xml')"/><xsl:message terminate="yes">FATAL</xsl:message></out>
  </xsl:template>
</xsl:stylesheet>