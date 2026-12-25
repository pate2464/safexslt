<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <out><inner xsl:exclude-result-prefixes="foo"><sub xmlns:foo="urn:foo">x</sub></inner></out>
  </xsl:template>
</xsl:stylesheet>