<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="page">
<html>
<head><title><xsl:value-of select="@title"/></title></head>
<body>
<xsl:apply-templates select="document('menu.xml')"/>
<h1><xsl:value-of select="@title"/></h1>
<xsl:apply-templates/>
</body>
</html>
</xsl:template>
<xsl:template match="menu">
<table><tr><xsl:apply-templates/></tr></table>
</xsl:template>
<xsl:template match="menuitem">
<td><a><xsl:attribute name="href"><xsl:value-of select="@href"/></xsl:attribute><xsl:apply-templates/></a></td>
</xsl:template>
</xsl:stylesheet>