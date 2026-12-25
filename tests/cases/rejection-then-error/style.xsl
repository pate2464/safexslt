<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- for `error-then-rejection`: the SAME two globals in the other order. The rejection is logged first and
       the arity error second, so the oracle names the arity error. Both sides must fail. -->
  <xsl:variable name="g0" select="document('da ta1.xml')"/>
  <xsl:variable name="g1" select="document()"/>
  <xsl:template match="/">
    <out>1</out>
  </xsl:template>
</xsl:stylesheet>