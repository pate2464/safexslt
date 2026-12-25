<?xml version="1.0" encoding="UTF-8"?>
<!-- The negative pattern starts at the right character when the positive one holds characters of several bytes. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="text" encoding="UTF-8"/>
<xsl:template match="/">
<xsl:value-of select="format-number(-7.5, '#,##0.0‰;neg 0.0 -')"/>|
<xsl:value-of select="format-number(-1234.5, '#,##0.00 €;(#,##0.00 €)')"/>|
<xsl:value-of select="format-number(1234.5, '#,##0.00 €;(#,##0.00 €)')"/>|
<xsl:value-of select="format-number(-1234.5, '£#,##0.00;-£#,##0.00')"/>|
<xsl:value-of select="format-number(-3, '¤¤0;')"/>|
</xsl:template>
</xsl:stylesheet>
