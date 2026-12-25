<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:xt="http://www.jclark.com/xt"
                extension-element-prefixes="xt">
<!-- probe a4 -- an undefined variable is a compile failure inside the AVT. -->
<xsl:template match="/">
  <out><xt:document href="../../../target/avt2-doc-undef-{$nope}.xml">hello</xt:document></out>
</xsl:template>

</xsl:stylesheet>
