<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions" xmlns:my="urn:my" extension-element-prefixes="func">
<!-- A function without end is an error, wherever the limit is met. -->
<func:function name="my:a"><xsl:param name="n"/><func:result select="1 + my:a($n)"/></func:function>
<xsl:template match="/"><r><xsl:value-of select="my:a(1)"/></r></xsl:template>
</xsl:stylesheet>
