<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:xt="http://www.jclark.com/xt"
                extension-element-prefixes="xt">

<!-- templates.c:336-353 — the document element's @href goes through
     xsltEvalAttrValueTemplate: `{1}` is an XPath expression, evaluated at
     RUNTIME against the input tree. The static (compile-time) read
     xsltEvalStaticAttrValueTemplate returns NULL for any value containing
     '{', so this value takes the dynamic path. -->
<xsl:template match="/">
  <out>
    <xt:document href="../../../target/avt2-doc-subst-{1}-x.xml">hello</xt:document>
  </out>
</xsl:template>

</xsl:stylesheet>