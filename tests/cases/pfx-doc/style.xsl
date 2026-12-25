<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:p="urn:p">
<xsl:template match="/"><out><xsl:copy-of select="document('nope.xml')"/><xsl:if test="not(document('nope.xml'))">MISSING</xsl:if></out></xsl:template>
</xsl:stylesheet>