<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<xsl:apply-templates select="document('target.xml')"/>
</out>
</xsl:template>
<xsl:template match="p">
<p>»<xsl:apply-templates/>»</p>
</xsl:template>
</xsl:stylesheet>