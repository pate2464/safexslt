<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- Depth-limit pin: the identity transform over a document whose nesting
       sits exactly at the parser's element-depth cap. parser.c:1778 (nodePush):
       the push fails when nodeNr > 256, so the 258TH element errors and 257
       nested elements (root + 256 <a>) are the last that fit; both sides must
       answer the same bytes (or both fail, for the -fail cases). -->
<xsl:template match="@*|node()"><xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy></xsl:template>
</xsl:stylesheet>
