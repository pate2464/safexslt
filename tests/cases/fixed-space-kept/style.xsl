<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- xml:space in the document is stronger than xsl:strip-space. -->
<xsl:output method="text" encoding="UTF-8"/>
<xsl:strip-space elements="*"/>
<xsl:template match="/"><xsl:for-each select="//*"><xsl:value-of select="concat(name(), count(text()), ' ')"/></xsl:for-each></xsl:template>
</xsl:stylesheet>
