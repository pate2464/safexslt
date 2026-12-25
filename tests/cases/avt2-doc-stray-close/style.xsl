<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:xt="http://www.jclark.com/xt"
                extension-element-prefixes="xt">
<!-- templates.c:364-367 (probe a22) -- a stray `}` AFTER a valid expression
     also fails, even though the scan keeps the earlier segments. -->
<xsl:template match="/">
  <out><xt:document href="../../../target/avt2-doc-close-{1}y}z.xml">hello</xt:document></out>
</xsl:template>

</xsl:stylesheet>
