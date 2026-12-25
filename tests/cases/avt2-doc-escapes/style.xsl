<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:xt="http://www.jclark.com/xt"
                extension-element-prefixes="xt">
<!-- templates.c:297-303/357-363 -- `{{` and `}}` are escaped braces: the
     value is the LITERAL {x}, which the URL then escapes. -->
<xsl:template match="/">
  <out><xt:document href="../../../target/avt2-doc-esc-{{x}}.xml">hello</xt:document></out>
</xsl:template>

</xsl:stylesheet>
