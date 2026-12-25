<!DOCTYPE xsl:stylesheet [<!ENTITY h "<xsl:value-of select='1'/>">]>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><html>&h;</html></xsl:template></xsl:stylesheet>
