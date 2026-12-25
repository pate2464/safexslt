<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- Probe P13 (the bug-90 shape), end to end: a with-param RTF feeds a
     value-of with DOE="yes" between two marked xsl:text wrappers — RTF
     string-value → marked output text → raw serializer. -->
<xsl:template match="/"><out><xsl:call-template name="wrap"><xsl:with-param name="c"><xsl:value-of select="//site"/></xsl:with-param></xsl:call-template></out></xsl:template>
<xsl:template name="wrap"><xsl:param name="c"/><xsl:text disable-output-escaping="yes">&lt;![CDATA[</xsl:text><xsl:value-of select="$c" disable-output-escaping="yes"/><xsl:text disable-output-escaping="yes">]]&gt;</xsl:text></xsl:template>

</xsl:stylesheet>