<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
  <out><xsl:copy-of select="//c//.//following-sibling::node()"/></out>
</xsl:template>
</xsl:stylesheet>