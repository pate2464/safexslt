<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions" xmlns:my="urn:my" extension-element-prefixes="func">
<!-- A function with nothing but parameters gives back its single argument. -->
<func:function name="my:a"><xsl:param name="n"/></func:function>
<func:function name="my:b"><xsl:param name="n"/><xsl:param name="m"/></func:function>
<xsl:template match="/"><r a="{my:a(7)}"><xsl:value-of select="my:b(8)"/></r></xsl:template>
</xsl:stylesheet>
