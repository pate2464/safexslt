<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<out>
<xsl:copy-of select="document('target.xml#xpointer(//p[1])')"/>
</out>
</xsl:template>
</xsl:stylesheet>