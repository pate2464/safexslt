<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- false() takes NO argument (xpath.c:7916 CHECK_ARITY(0)). -->
<xsl:template match="/">
  <out><xsl:value-of select="false('x')"/></out>
</xsl:template>
</xsl:stylesheet>