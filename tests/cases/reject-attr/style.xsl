<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:variable name="u" select="'da ta.xml'"/>
<xsl:template match="/"><out foo="{document($u)}"/></xsl:template>
</xsl:stylesheet>