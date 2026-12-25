<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- rejection side: an UNPARENTHESISED call is the FilterExpr's primary itself, so xmlXPathCompPrimaryExpr
       (:10411) leaves XPATH_OP_FUNCTION (:10330) as ch1 with no SORT wrapper. The parenthesised twin in
       filter-pos-first DOES answer, which is the whole discriminator. -->
  <xsl:template match="/">
    <out><xsl:value-of select="count(//a)[1]"/></out>
  </xsl:template>
</xsl:stylesheet>