<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:exsl="http://exslt.org/common" extension-element-prefixes="exsl">
<xsl:template match="/">
<xsl:if test="true()"/><xsl:param name="p"/>
<exsl:document href="o1.xml">W</exsl:document></xsl:template>
</xsl:stylesheet>