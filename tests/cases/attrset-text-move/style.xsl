<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:variable name="f" select="3.5"/>
<!-- attributes.c:467: the load-time xsl:text move applies to attribute children too;
     the value must concatenate value-of with the moved text. -->
<xsl:attribute-set name="t"><xsl:attribute name="font-size"><xsl:value-of select="$f * 2"/><xsl:text>pt</xsl:text></xsl:attribute><xsl:attribute name="x"><xsl:text>1</xsl:text><xsl:text>2</xsl:text></xsl:attribute></xsl:attribute-set>
<!-- a nameless set returns before its children are walked (attributes.c:380):
     its children must not be touched and the load must still succeed -->
<xsl:attribute-set><xsl:attribute name="gone"><xsl:text>x</xsl:text></xsl:attribute></xsl:attribute-set>
<xsl:template match="/">
<o><t xsl:use-attribute-sets="t"/><t xsl:use-attribute-sets="t" font-size="9pt"/><xsl:element name="e" use-attribute-sets="t"/></o>
</xsl:template>
</xsl:stylesheet>