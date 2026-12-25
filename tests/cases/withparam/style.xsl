<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- the with-param road's `runtime error:` context line names the DECLARING `<xsl:with-param>` element, not
     the `xsl:call-template`.

     variables.c:925-928 (xsltBuildVariable) passes `comp->inst` — the element
     that DECLARED the variable — to xsltTransformError. For a local
     `<xsl:variable>` the sequence constructor pins `ctxt->inst` to that same
     node (transform.c:2781), so the two agree; but an `<xsl:with-param>` is
     evaluated from xsltCallTemplate (transform.c:4784), where `ctxt->inst` is
     still the call-template. Naming `inst` would print `element call-template`;
     the declaring node names `element with-param` instead. -->
<xsl:template match="/">
  <call/>
  <xsl:call-template name="t">
    <xsl:with-param name="p" select="$q:nope"/>
  </xsl:call-template>
</xsl:template>

<xsl:template name="t">
  <o><xsl:value-of select="$p"/></o>
</xsl:template>

</xsl:stylesheet>