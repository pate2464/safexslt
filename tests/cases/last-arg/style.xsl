<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- last() takes NO argument (xpath.c:6911 CHECK_ARITY(0)); xalan's positionerr01 is `last(*,2)` and
     positionerr05 is `last(a)`. -->
<xsl:template match="/">
  <out><xsl:value-of select="last(*,2)"/></out>
</xsl:template>
</xsl:stylesheet>