<!-- Digits that need more than one byte. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="text" encoding="UTF-8"/>
<xsl:decimal-format zero-digit="&#x660;"/>
<xsl:template match="/">
<xsl:value-of select="format-number(1234567.89, '#,##&#x660;.&#x660;&#x660;')"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
