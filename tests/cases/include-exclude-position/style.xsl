<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:include href="mod1.xsl"/>
  <xsl:include href="mod2.xsl"/>
  <xsl:template match="/">
    <a><xsl:call-template name="t1"/><xsl:call-template name="t2"/></a>
  </xsl:template>
</xsl:stylesheet>