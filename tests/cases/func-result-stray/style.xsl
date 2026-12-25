<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  extension-element-prefixes="func">

  <!-- a `func:result` with NO `func:function` ancestor is `style->errors++` (libexslt/functions.c:619-632 —
       the ancestor walk reaches the top of the tree), so the stylesheet never loads and the run FAILS on both
       sides. -->
  <xsl:template match="/">
    <out><func:result select="1"/></out>
  </xsl:template>
</xsl:stylesheet>