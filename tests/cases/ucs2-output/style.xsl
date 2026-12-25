<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- UCS-2 output: the Windows difftest oracle (lxml) answers BIG-endian
       pairs, the Linux judge LITTLE-endian pairs. One case pins the split: it
       passes on both platforms only if each emits its own endianness. -->
  <xsl:output method="xml" encoding="UCS-2" omit-xml-declaration="yes" indent="no"/>
  <xsl:template match="/">
    <out><xsl:value-of select="//doc"/></out>
  </xsl:template>
</xsl:stylesheet>