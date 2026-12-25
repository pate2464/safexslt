<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:variable name="g1" select="document('da ta1.xml')"/>
<xsl:variable name="g2" select="document('da ta2.xml')"/>
<xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>