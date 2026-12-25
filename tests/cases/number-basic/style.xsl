<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<xsl:template match="/">
  <out>
    <a><xsl:number value="7" format="1. "/></a>
    <b><xsl:number value="1234567" grouping-separator="." grouping-size="3"/></b>
    <c><xsl:number value="1990" format="I"/></c>
    <d><xsl:number value="27" format="a"/></d>
    <e><xsl:number value="-1"/></e>
    <f><xsl:number value="number('abc')"/></f>
  </out>
</xsl:template>

</xsl:stylesheet>