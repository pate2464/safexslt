<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- An empty template `{}` compiles to ZERO segments: xsltEvalAVT returns
     NULL, templates.c:810-827 reports "Failed to evaluate the AVT" and the
     transform fails. Same for a stray `}` (attrvt.c:321 — a message only, so
     the stylesheet loads but the attribute still evaluates to NULL). -->
<xsl:template match="/">
  <out a="{}"/>
</xsl:template>

</xsl:stylesheet>