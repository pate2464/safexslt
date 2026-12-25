<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- diagnosis: what does element-available() answer in libxslt? bug-200 relies on
     element-available('apply-templates') being TRUE in a match predicate. Variations: unprefixed core name,
     prefixed form, a non-XSLT name, and a foreign-namespace name. -->
<xsl:template match="/">
  <r>
    <xsl:value-of select="element-available('apply-templates')"/>
    <xsl:text> </xsl:text>
    <xsl:value-of select="element-available('xsl:apply-templates')"/>
    <xsl:text> </xsl:text>
    <xsl:value-of select="element-available('bogus')"/>
    <xsl:text> </xsl:text>
    <xsl:value-of select="element-available('xsl:choose')"/>
    <xsl:text> </xsl:text>
    <xsl:value-of select="function-available('concat')"/>
    <xsl:text> </xsl:text>
    <xsl:value-of select="function-available('bogus')"/>
  </r>
</xsl:template>

</xsl:stylesheet>