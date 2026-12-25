<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:func="http://exslt.org/functions"
                extension-element-prefixes="func">
<!-- xsltRegisterExtPrefix fires xsltStyleGetExtData at PREFIX-registration time (extensions.c:596-597,
     xslt.c:1663), BEFORE the top-level walk — so an extension-element-prefixes token bound to the functions
     URI puts it in extInfos and exempts even the FIRST function's body: the xsl:text is NOT rejected. rc 0,
     stdout compared (the function IS called — the declared prefix also fixes the func:result dispatch). A
     broken prefix escape answers rc 5 here. -->
  <func:function name="func:empty-text">
    <xsl:text/>
    <func:result select="'ok'"/>
  </func:function>
  <xsl:template match="/">
    <r><xsl:value-of select="func:empty-text()"/></r>
  </xsl:template>
</xsl:stylesheet>