<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- the POSITIVE ratchet. The charset check runs on the RAW uri, and `%20` IS a pchar (ISA_PCT_ENCODED,
       uri-2.11.9.c:192-193), so `da%20ta.xml` PARSES and is then unescaped into the file whose NAME holds the
       space. Both sides must SUCCEED with the same bytes — this fails if the new check is over-strict (it
       would reject a legal uri) or if the unescaping is lost. -->
  <xsl:template match="/">
    <out><xsl:copy-of select="document('da%20ta.xml')"/></out>
  </xsl:template>
</xsl:stylesheet>