<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:str="http://exslt.org/strings"
  exclude-result-prefixes="str">

  <!-- pin: `str:concat` (strings.c:500-544) checks the arity at :506 and the type at :511, BOTH through the
       printing macros, so a string argument prints `XPath error : Invalid type`. Both sides FAIL (rc 10); the
       five static str helpers' arity arms are the same road. -->
  <xsl:template match="/">
    <out><xsl:value-of select="str:concat('a')"/></out>
  </xsl:template>

</xsl:stylesheet>