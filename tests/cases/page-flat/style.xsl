<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="page">
<html>
<xsl:apply-templates select="document('menu.xml')"/>
</html>
</xsl:template>
<xsl:template match="menu">
<table>M</table>
</xsl:template>
</xsl:stylesheet>