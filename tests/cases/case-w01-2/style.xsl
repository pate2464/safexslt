<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:xalan="org.apache.xalan.xslt.extensions.Redirect" extension-element-prefixes="xalan">
  <xsl:template match="/"><r><xalan:write select="1+"/></r></xsl:template>
</xsl:stylesheet>