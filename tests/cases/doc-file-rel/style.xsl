<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><out><xsl:value-of select="count(document('file:///sub/doc.xml'))"/></out></xsl:template>
</xsl:stylesheet>