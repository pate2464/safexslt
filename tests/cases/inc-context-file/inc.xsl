<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:key name="k" match="i a" use="@@"/>
  <xsl:template match="i"><o><xsl:value-of select="1+"/></o></xsl:template>
</xsl:stylesheet>