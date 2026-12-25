<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- EVERY construct below is a `style->warnings++` arm of libxslt's parse-time precompute (preproc.c:1237
       value-of DOE, :1451 number level, :1467/:1472/:1477 letter-value, :1377 with-param content). None of
       them rejects the load and none changes the RESULT — the defaults are used — so stdout and the exit code
       must stay identical on both sides. -->
  <xsl:template name="t">
    <xsl:param name="p"/>
    <out><xsl:value-of select="$p"/></out>
  </xsl:template>
  <xsl:template match="/">
    <a><xsl:value-of select="'x'" disable-output-escaping="maybe"/></a>
    <b><xsl:value-of select="'y'" disable-output-escaping=""/></b>
    <c><xsl:number level="bogus"/></c>
    <d><xsl:number letter-value="alphabetic"/></d>
    <e><xsl:number letter-value="traditional"/></e>
    <f><xsl:number letter-value="zz"/></f>
    <g>
      <xsl:call-template name="t">
        <xsl:with-param name="p" select="'z'">content</xsl:with-param>
      </xsl:call-template>
    </g>
  </xsl:template>
</xsl:stylesheet>