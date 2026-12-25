<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:decimal-format name="zz:f"/>
<xsl:template match="/"><out><xsl:number format="p:f"/></out></xsl:template>
</xsl:stylesheet>