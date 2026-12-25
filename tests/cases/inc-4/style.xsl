<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o><xsl:apply-templates/></o></xsl:template>
<xsl:template match="kid"><ki/></xsl:template>
<xsl:include href="inc.xsl"/>
<xsl:strip-space/>
</xsl:stylesheet>