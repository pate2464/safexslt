<?xml version="1.0"?>
<!-- with TWO includes: the template sits BETWEEN them, so only the FIRST include's token (`ex1`) is
     registered. It uses the SECOND one (`ex2`), which is not a token yet — `ex2:b` is copied, not dispatched. -->
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:ex1="http://example.org/ext1"
  xmlns:ex2="http://example.org/ext2">

  <xsl:include href="inc1.xsl"/>

  <xsl:template match="/">
    <out><ex2:b/></out>
  </xsl:template>

  <xsl:include href="inc2.xsl"/>

</xsl:stylesheet>