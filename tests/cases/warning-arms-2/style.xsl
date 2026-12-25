<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- BOTH constructs below are libxslt `style->warnings++` arms, and neither rejects the load nor changes
       the RESULT — so stdout and the exit code must stay identical on both sides. (1) xslt.c:1442 — the
       decimal-format @name with an UNBOUND prefix: xsltGetQNameURI's bare line, the element is skipped,
       warnings++. (2) preproc.c:2338 — `<xsl:bogus/>` inside the template: "xsltStylePreCompute: unknown
       xsl:bogus" (the guard reads forwards_compatible == 0; version="1.0" keeps it live). The comment is a
       CONTROL: a known name warns nothing. The unknown-with- fallback emits the fallback text (bug-60 shape)
       on both sides. -->
  <xsl:decimal-format name="zz:f" decimal-separator="*"/>
  <xsl:template match="/">
    <a><xsl:bogus/></a>
    <b><xsl:comment>known</xsl:comment></b>
    <c><xsl:bogus><xsl:fallback>fb</xsl:fallback></xsl:bogus></c>
  </xsl:template>
</xsl:stylesheet>