<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:bb="urn:bb">
  <xsl:namespace-alias stylesheet-prefix="#default" result-prefix="bb"/>
  <xsl:template match="/r">
    <xsl:if test="c"><inner/></xsl:if>
  </xsl:template>
</xsl:stylesheet>