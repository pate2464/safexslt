<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- `.//.` from an element context: the stream walk starts at the context node
     and never pushes it, so `r` itself is EXCLUDED (xpath.c:13685-13714) and
     the rest is in document order. -->
<xsl:template match="r">
  <out><xsl:copy-of select=".//."/></out>
</xsl:template>

</xsl:stylesheet>