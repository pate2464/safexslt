<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:xt="http://www.jclark.com/xt"
                extension-element-prefixes="xt">
<!-- probe a3 -- the expression fails to compile, so
     xsltEvalXPathStringNs sets state=STOPPED and the result is dropped. -->
<xsl:template match="/">
  <out><xt:document href="../../../target/avt2-doc-bad-{1 +}.xml">hello</xt:document></out>
</xsl:template>

</xsl:stylesheet>
