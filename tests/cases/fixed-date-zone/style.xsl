<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:date="http://exslt.org/dates-and-times" exclude-result-prefixes="date">
<!-- A sum has a time zone only if the date has one. -->
<xsl:output method="text" encoding="UTF-8"/>
<xsl:template match="/">
<xsl:value-of select="date:add('2004-01-01T00:00:00', 'P1DT1H')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="date:add('2004-01-01T00:00:00', '-PT1S')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="date:add('2004-01-01T00:00:00Z', 'PT1S')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="date:add('2004-01-01T00:00:00+00:00', 'PT1S')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="date:add('2004-01-01T00:00:00-05:00', 'PT1S')"/><xsl:text>&#10;</xsl:text>
<xsl:value-of select="date:add('2004-01-01', 'P1D')"/><xsl:text>&#10;</xsl:text>
</xsl:template>
</xsl:stylesheet>
