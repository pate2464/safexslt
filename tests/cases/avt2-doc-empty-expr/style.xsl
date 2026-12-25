<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:xt="http://www.jclark.com/xt"
                extension-element-prefixes="xt">
<!-- probe b7 -- an expression with an empty node-set yields the empty
     string, and the literal text around it survives. -->
<xsl:template match="/">
  <out><xt:document href="../../../target/avt2-doc-empty-{//nope}.xml">hello</xt:document></out>
</xsl:template>

</xsl:stylesheet>
