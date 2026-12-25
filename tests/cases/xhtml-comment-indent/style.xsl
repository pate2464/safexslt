<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="xml" indent="yes" doctype-public="-//W3C//DTD XHTML 1.0 Strict//EN" doctype-system="http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd"/>
<xsl:template match="/"><html><head><xsl:comment>a</xsl:comment><title>t</title></head><body><xsl:comment>b</xsl:comment><div><xsl:processing-instruction name="p">c</xsl:processing-instruction><p>x<xsl:comment>d</xsl:comment></p></div></body></html></xsl:template>
</xsl:stylesheet>
