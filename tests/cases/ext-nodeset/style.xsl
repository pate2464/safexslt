<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:saxon="http://icl.com/saxon">
  <xsl:variable name="v"><a>1</a><b>2</b></xsl:variable>
  <xsl:template match="/">
    <out><xsl:value-of select="count(saxon:node-set($v))"/><xsl:value-of select="string(saxon:node-set($v))"/></out>
  </xsl:template>
</xsl:stylesheet>