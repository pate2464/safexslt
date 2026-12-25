<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="a">
  <n><xsl:number count="a" from="doc" level="multiple"/></n>
</xsl:template>
</xsl:stylesheet>