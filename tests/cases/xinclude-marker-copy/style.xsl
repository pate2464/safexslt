<?xml version="1.0"?>
<!-- markers never leak into the output — identity copy, the default apply-templates and copy-of all skip the
     XINCLUDE_START/END nodes (xsltCopyTree, transform.c:1669), and the comment/text around the include slot
     keep their places. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:xi="http://www.w3.org/2003/XInclude">
<xsl:template match="/"><out><xsl:apply-templates/><cp><xsl:copy-of select="r"/></cp></out></xsl:template>
<xsl:template match="@*|node()"><xsl:copy><xsl:apply-templates select="node()|@*"/></xsl:copy></xsl:template>
</xsl:stylesheet>