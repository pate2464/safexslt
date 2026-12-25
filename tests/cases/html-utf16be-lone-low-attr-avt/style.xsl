<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><r a="{translate(//@a,'x','y')}"/><r2 b="{substring(//@a,2,2)}"/><r3 c="{@a}"/></xsl:template>
</xsl:stylesheet>