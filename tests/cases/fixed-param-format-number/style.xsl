<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- An expression on the command line can format numbers. -->
<xsl:output method="text" encoding="UTF-8"/>
<xsl:decimal-format name="de" decimal-separator="," grouping-separator="."/>
<xsl:param name="a"/>
<xsl:param name="b"/>
<xsl:template match="/">
<xsl:value-of select="$a"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="$b"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
