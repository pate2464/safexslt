<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:m="urn:m">
<!-- From a namespace node the walk goes on behind its element, also for the one of xml, which no element declares. -->
<xsl:output omit-xml-declaration="yes"/>
<xsl:template match="/"><r><xsl:for-each select="//i"><i f="{count(namespace::*/following::*)}" p="{count(namespace::*/preceding::*)}" x="{count(namespace::xml/following::node())}" y="{count(namespace::m/preceding::node())}" n="{name(namespace::*[1]/following::*[1])}"/></xsl:for-each></r></xsl:template>
</xsl:stylesheet>
