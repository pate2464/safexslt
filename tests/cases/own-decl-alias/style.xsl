<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:a="urn:a" xmlns:b="urn:b">
  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:template match="/r">
    <x xmlns:a="urn:a">t</x>
  </xsl:template>
</xsl:stylesheet>