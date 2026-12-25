<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns="urn:d" xmlns:b="urn:b">
  <xsl:namespace-alias stylesheet-prefix="#default" result-prefix="b"/>
  <xsl:template match="/r">
    <root><child/></root>
  </xsl:template>
</xsl:stylesheet>