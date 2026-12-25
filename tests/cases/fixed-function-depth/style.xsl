<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions" xmlns:my="urn:my" extension-element-prefixes="func">
<!-- A function that calls itself 1,400 times. -->
<xsl:output method="text" encoding="UTF-8"/>
<func:function name="my:down"><xsl:param name="n"/><func:result select="$n = 0 or my:down($n - 1)"/></func:function>
<xsl:template match="/">
<xsl:value-of select="my:down(10)"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="my:down(1400)"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
