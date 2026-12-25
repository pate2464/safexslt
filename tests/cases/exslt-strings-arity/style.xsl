<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:str="http://exslt.org/strings"
  exclude-result-prefixes="str">

  <!-- pin: wrong arity FAILS the run (strings.c:36-39 / :139-142 — xmlXPathSetArityError; oracle-probed: rc
       != 0, "Invalid number of arguments"). A both-fail case only stays green while BOTH sides fail, so
       answering something here would turn it red. The unit test tokenize_and_split_reject_wrong_arity pins
       all four shapes. -->
  <xsl:template match="/">
    <out><xsl:value-of select="str:split('a','b','c')"/></out>
  </xsl:template>

</xsl:stylesheet>