<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:n="urn:n"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt n"
    extension-element-prefixes="xt">
<!-- transform.c:4744-4757 has TWO arms and they print DIFFERENT text: :4748's "The called template '{%s}%s'
     was not found." when comp->ns != NULL, and :4752's plain "The called template '%s' was not found."
     otherwise. -->
<xsl:template match="/">
  <out><xsl:call-template name="n:nope"/>
  <xt:document href="out.xml"><d>d</d></xt:document></out>
</xsl:template>
</xsl:stylesheet>