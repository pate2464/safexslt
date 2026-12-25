<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:xt="http://www.jclark.com/xt"
                extension-element-prefixes="xt">
<!-- templates.c:318-322 (probe a7) -- an unmatched `{` raises the context
     state, so the result is dropped and the transform fails. This is the
     RUNTIME scan (templates.c), not attrvt.c's compile-time one. -->
<xsl:template match="/">
  <out><xt:document href="../../../target/avt2-doc-open-{x.xml">hello</xt:document></out>
</xsl:template>

</xsl:stylesheet>
