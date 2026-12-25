<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:f="f.uri"
  extension-element-prefixes="func">

  <!-- xslt.c:3642-3646 skips a foreign TOP-LEVEL child's content only when its URI is NOT a declared
       extension (xsltCheckExtURI, extensions.c:1256 walks style->nsDefs comparing HREFs). With
       extension-element-prefixes="func" the URI IS declared, so libxslt descends INTO the func:function body
       and deletes its comments and blank text (xslt.c:3613-3634) — the body the CALL will instantiate stays
       clean. The comments/blank text are invisible in the output either way (the function is never called),
       so this case LOCKS that both sides load it and the definition is available. -->
  <func:function name="f:total">
    <!-- a comment inside the body -->
    <xsl:param name="n" select="0"/>
    <!-- another -->
    <func:result select="$n"/>
  </func:function>

  <xsl:template match="/">
    <out>avail:<xsl:value-of select="function-available('f:total')"/></out>
  </xsl:template>
</xsl:stylesheet>