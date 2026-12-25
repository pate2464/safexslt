<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:xt="http://www.jclark.com/xt"
                xmlns:saxon="http://icl.com/saxon"
                extension-element-prefixes="xt saxon">
  <xsl:template match="/">
    <out>
      <xt:document href="../../../target/extdoc-static-1.xml">hello</xt:document>
      <saxon:output file="../../../target/extdoc-static-2.xml">world</saxon:output>
    </out>
  </xsl:template>
</xsl:stylesheet>