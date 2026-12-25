<?xml version="1.0"?>
<!-- The SAME token table drives xsltCheckParentElement's extension-ancestor
     escape (preproc.c:188-200, style->extInfos / nsDefs). The for-each is in a
     template ABOVE the include, so `ex` is not a token when the sort is checked
     and the wrapper does not exempt it: the load fails rc 5 with
     "element sort is not allowed within that context". -->
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:ex="http://example.org/ext">

  <xsl:template match="/">
    <out><xsl:for-each select="b"><ex:w><xsl:sort select="."/></ex:w></xsl:for-each></out>
  </xsl:template>

  <xsl:include href="inc.xsl"/>

</xsl:stylesheet>