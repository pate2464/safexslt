<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:s="http://icl.com/saxon" extension-element-prefixes="s">
<!-- Inside the elements of an active extension module xsl:sort may stand anywhere. -->
<xsl:template match="/"><o><xsl:if test="r/none"><s:x><b><xsl:sort select="."/></b></s:x></xsl:if>ok</o></xsl:template>
</xsl:stylesheet>
