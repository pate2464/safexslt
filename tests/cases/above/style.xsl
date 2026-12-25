<?xml version="1.0"?>
<!-- the template is ABOVE the xsl:include, so when libxslt parses it the parent style's nsDefs do NOT yet
     hold the include's `ex` token (xslt.c:5022 xsltCheckExtPrefix). `ex:a` is therefore NOT an extension
     element: it is copied as a literal result element, its xmlns:ex declaration is inherited onto <out>, and
     the run SUCCEEDS. -->
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:ex="http://example.org/ext">

  <xsl:template match="/">
    <out><ex:a/></out>
  </xsl:template>

  <xsl:include href="inc.xsl"/>

</xsl:stylesheet>