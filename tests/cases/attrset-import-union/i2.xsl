<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:attribute-set name="s1"><xsl:attribute name="baz">two</xsl:attribute><xsl:attribute name="poo">twenty</xsl:attribute></xsl:attribute-set>
<xsl:attribute-set name="s2"><xsl:attribute name="a2">2</xsl:attribute></xsl:attribute-set>
<xsl:attribute-set name="s5"><xsl:attribute name="p2">Q</xsl:attribute></xsl:attribute-set>
<xsl:attribute-set name="s6"><xsl:attribute name="c">C2</xsl:attribute></xsl:attribute-set>
<xsl:attribute-set name="s7" use-attribute-sets="s8"><xsl:attribute name="b1">B</xsl:attribute></xsl:attribute-set>
</xsl:stylesheet>