<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <r><xsl:foo-of select="/Fuhrpark"><xsl:fallback>FB</xsl:fallback><own/></xsl:foo-of></r>
  </xsl:template>
</xsl:stylesheet>