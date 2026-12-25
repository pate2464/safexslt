<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:str="http://exslt.org/strings"
  exclude-result-prefixes="str">

  <!-- an encoding argument that is NOT exactly "UTF-8" makes libexslt's early return (strings.c:248-252 /
       :298-302) leave the remaining arguments on the XPath stack, so libxml2's post-call check
       (xpath.c:13197, `ctxt->valueNr != frame + 1`) raises XPATH_STACK_ERROR and the transform FAILS.
       Oracle-probed: both shapes below end with "XPath evaluation returned no result." — if we ever answered
       the empty string instead, our side would succeed and this case would turn red. -->
  <xsl:template match="/">
    <out>
      <xsl:value-of select="str:encode-uri('a b', true(), 'utf-8')"/>
    </out>
  </xsl:template>

</xsl:stylesheet>