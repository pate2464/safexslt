<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:xt="http://www.jclark.com/xt"
                extension-element-prefixes="xt">
<!-- probe c5/c3 -- a top-level variable is in scope in the runtime AVT.
     The prefix map is the stylesheet's gathered namespaces
     (templates.c:339 xmlGetNsList), so an undeclared prefix fails. -->
<xsl:variable name="v" select="'q'"/>
<xsl:template match="/">
  <out><xt:document href="../../../target/avt2-doc-var-{$v}.xml">hello</xt:document></out>
</xsl:template>

</xsl:stylesheet>
