<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:a="urn:a" xmlns:b="urn:b">
  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="#default"/>
  <xsl:template match="/r">
    <x a:attr="w" b:attr="v"/>
  </xsl:template>
</xsl:stylesheet>