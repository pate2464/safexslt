<!-- Two closing braces in attributes. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<xsl:element name="b" namespace="u}}v"><c a="x}}y"/></xsl:element>
</xsl:template>
</xsl:stylesheet>
