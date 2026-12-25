<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
  <xsl:variable name="v" select="1+"><a/><b/></xsl:variable>
  <out><xsl:value-of select="$v"/></out>
</xsl:template>
</xsl:stylesheet>