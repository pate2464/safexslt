<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:a="urn:a" xmlns:b="urn:b" xmlns:c="urn:c">
  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="c"/>
  <xsl:template match="/r">
    <a:x/>
  </xsl:template>
</xsl:stylesheet>