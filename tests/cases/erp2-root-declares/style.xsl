<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:foo="urn:foo">
  <xsl:template match="/">
    <out><inner xsl:exclude-result-prefixes="foo" xmlns:foo="urn:foo">x</inner></out>
  </xsl:template>
</xsl:stylesheet>