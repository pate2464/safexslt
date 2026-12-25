<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:import href="i1.xsl"/>
<xsl:import href="i2.xsl"/>
<xsl:import href="i3.xsl"/>
<xsl:import href="i4.xsl"/>
<xsl:attribute-set name="s5"><xsl:attribute name="t1">T</xsl:attribute></xsl:attribute-set>
<xsl:template match="t1"><foo xsl:use-attribute-sets="s1"/></xsl:template>
<xsl:template match="t2"><foo xsl:use-attribute-sets="s2"/></xsl:template>
<xsl:template match="t3"><foo xsl:use-attribute-sets="s3"/></xsl:template>
<xsl:template match="t4"><foo xsl:use-attribute-sets="s4"/></xsl:template>
<xsl:template match="t5"><foo xsl:use-attribute-sets="s5"/></xsl:template>
<xsl:template match="t6"><foo xsl:use-attribute-sets="s6"/></xsl:template>
<xsl:template match="t7"><foo xsl:use-attribute-sets="s7"/></xsl:template>
<xsl:template match="/"><o><xsl:apply-templates/></o></xsl:template>
</xsl:stylesheet>