<?xml version="1.0"?>
<!-- The over-marking guard in the other direction: the template is BELOW the
     xsl:include, so the parent style's nsDefs DO hold `ex` by the time it is
     parsed. `ex:a` is marked (preproc.c:2357-2365), the EXSLT module has no
     `a` element, no xsl:fallback is present, so the dispatch fails
     (transform.c:2869-2873) and the run ends rc 9 with an empty result. -->
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:ex="http://example.org/ext">

  <xsl:include href="inc.xsl"/>

  <xsl:template match="/">
    <out><ex:a/></out>
  </xsl:template>

</xsl:stylesheet>