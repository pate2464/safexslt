<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- Variables that hold more than one text, compared with texts. -->
<xsl:output method="text" encoding="UTF-8"/>
<xsl:variable name="a"><a>1</a><a>2</a></xsl:variable><xsl:variable name="b">x<b>y</b></xsl:variable><xsl:variable name="c"><b>x</b>y</xsl:variable><xsl:variable name="d"><xsl:comment>c</xsl:comment>xy</xsl:variable><xsl:variable name="t">xy</xsl:variable><xsl:variable name="e"/>
<xsl:template match="/">
<xsl:value-of select="string($a = '12')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string($a != '12')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string($a = 12)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string($b = 'xy')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string($b = $c)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string($b != $c)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string($b = $b)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string($b != $b)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string($c = //v)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string($d = 'xy')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string($t = 'xy')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string($t = //v)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string($e = '')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="string($b = //e/node())"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
