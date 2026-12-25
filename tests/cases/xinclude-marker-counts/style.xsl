<?xml version="1.0"?>
<!-- the judge leaves XINCLUDE_START/END markers where the include was, but every XPath node test requires an
     ELEMENT-type node, so the markers are invisible to counts and axes alike. These numbers pin that: the
     include slot contributes its replacement only. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:xi="http://www.w3.org/2003/XInclude">
<xsl:output method="text"/>
<xsl:template match="/">all=<xsl:value-of select="count(//*)"/> inc=<xsl:value-of select="count(//xi:include)"/> node=<xsl:value-of select="count(//node())"/> text=<xsl:value-of select="count(//text())"/> rnode=<xsl:value-of select="count(r/node())"/> rstar=<xsl:value-of select="count(r/*)"/> last=<xsl:value-of select="name(r/*[last()])"/> fsib=<xsl:value-of select="count(//f/following-sibling::*)"/> psib=<xsl:value-of select="count(//f/preceding-sibling::*)"/> fsibn=<xsl:value-of select="count(//f/following-sibling::node())"/> par=<xsl:value-of select="count(//f/parent::node())"/> anc=<xsl:value-of select="count(//f/ancestor::node())"/> comm=<xsl:value-of select="count(//comment())"/> num=<xsl:for-each select="//p"><xsl:number level="multiple"/><xsl:value-of select="."/> </xsl:for-each>
</xsl:template>
</xsl:stylesheet>