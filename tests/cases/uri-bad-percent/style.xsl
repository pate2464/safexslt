<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- a '%' that is NOT followed by two hex digits is not a pchar (ISA_PCT_ENCODED, uri-2.11.9.c:192-193), so
       `%zz.xml` stops the segment at the '%' and the whole-string check rejects it. `100%.xml` is the same
       shape with a digit prefix. Both sides fail; the message is unscored. -->
  <xsl:template match="/">
    <out><xsl:value-of select="document('%zz.xml')"/></out>
  </xsl:template>
</xsl:stylesheet>