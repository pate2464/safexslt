<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:variable name="v"><a>hi</a></xsl:variable>
<xsl:template match="/"><out><xsl:value-of select="$v//a"/></out></xsl:template>
</xsl:stylesheet>