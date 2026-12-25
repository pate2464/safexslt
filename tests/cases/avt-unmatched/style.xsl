<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- attrvt.c:266-271 — an unmatched `{` is style->errors++, so the stylesheet
     does not load (xsltproc exits non-zero). -->
<xsl:template match="/">
  <out a="{x"/>
</xsl:template>

</xsl:stylesheet>