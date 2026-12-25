<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:p="urn:p"
                xmlns:redirect="org.apache.xalan.xslt.extensions.Redirect"
                extension-element-prefixes="redirect">
  <xsl:output method="text"/>
  <xsl:key name="k" match="a" use="@v"/>
  <xsl:template match="/">
    <redirect:write select="concat('../../../target/m217c2c2-wselect.txt', key('p:k','x'))">w</redirect:write>
    <out>done</out>
  </xsl:template>
</xsl:stylesheet>