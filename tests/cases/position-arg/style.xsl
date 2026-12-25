<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- position() takes NO argument (xpath.c:6932 CHECK_ARITY(0)); xalan's positionerr02 is `position(b)=1`. -->
<xsl:template match="/">
  <out><xsl:value-of select="position(b)=1"/></out>
</xsl:template>
</xsl:stylesheet>