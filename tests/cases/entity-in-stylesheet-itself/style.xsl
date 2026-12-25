<!DOCTYPE xsl:stylesheet [<!ENTITY h "<p:x/>">]>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:p="k">
<xsl:template match="p:x">hit</xsl:template><xsl:template match="/"><xsl:copy-of select="document('')//*[local-name()='x']"/><xsl:variable name="v">&h;</xsl:variable><xsl:copy-of select="$v"/></xsl:template></xsl:stylesheet>
