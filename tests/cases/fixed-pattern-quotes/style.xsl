<!-- Quoted text in the patterns of format-number. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="text" encoding="UTF-8"/>
<xsl:template match="/">
<xsl:value-of select="format-number(5, &quot;0'x'&quot;)"/>/<xsl:value-of select="format-number(-5, &quot;0'x'&quot;)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(5, &quot;0'%'&quot;)"/>/<xsl:value-of select="format-number(-5, &quot;0'%'&quot;)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(5, &quot;'#'0&quot;)"/>/<xsl:value-of select="format-number(-5, &quot;'#'0&quot;)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(5, &quot;0''&quot;)"/>/<xsl:value-of select="format-number(-5, &quot;0''&quot;)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(5, &quot;'a''b'0&quot;)"/>/<xsl:value-of select="format-number(-5, &quot;'a''b'0&quot;)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(5, &quot;0.0' km'&quot;)"/>/<xsl:value-of select="format-number(-5, &quot;0.0' km'&quot;)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(5, &quot;'a;b'0;'c'0&quot;)"/>/<xsl:value-of select="format-number(-5, &quot;'a;b'0;'c'0&quot;)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(5, &quot;'a'0;'b'0&quot;)"/>/<xsl:value-of select="format-number(-5, &quot;'a'0;'b'0&quot;)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(5, &quot;0 'Stück'&quot;)"/>/<xsl:value-of select="format-number(-5, &quot;0 'Stück'&quot;)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="format-number(5, &quot;0%&quot;)"/>/<xsl:value-of select="format-number(-5, &quot;0%&quot;)"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
