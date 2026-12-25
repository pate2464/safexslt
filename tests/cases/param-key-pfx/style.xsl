<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:p="urn:p">
  <xsl:output method="text"/>
  <xsl:key name="k" match="a" use="@v"/>
  <xsl:template match="/"><out><xsl:value-of select="$v"/></out></xsl:template>
</xsl:stylesheet>