<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" >
  <xsl:import href="sub/import.xsl"/>
  <xsl:template match="page"><r><xsl:if test="key('k','SUB')">KEY-SUB</xsl:if><xsl:if test="key('k','TOP')">KEY-TOP</xsl:if></r></xsl:template>
</xsl:stylesheet>
