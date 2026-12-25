<?xml version="1.0"?>
<!-- through a NESTED include: the principal's template is above the outer xsl:include, so neither mid.xsl's
     nor inc.xsl's parse has run yet and `ex` is not a token. `ex:a` is copied, not dispatched. -->
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:ex="http://example.org/ext">

  <xsl:template match="/">
    <out><ex:a/></out>
  </xsl:template>

  <xsl:include href="mid.xsl"/>

</xsl:stylesheet>