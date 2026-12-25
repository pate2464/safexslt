<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <!-- Soak stylesheet: a product catalog merged with a price list loaded by
       document(). Products keep their catalog order sorted by name and take
       the price from the other document when one exists; prices with no
       catalog entry are listed as orphans. Cross-document matching is plain
       XPath (node-set = string predicates), no cross-document key(). -->

  <xsl:output method="xml" indent="yes"/>

  <xsl:template match="/">
    <xsl:variable name="prices" select="document('prices.xml')"/>
    <merged currency="{$prices/prices/@currency}">
      <products>
        <xsl:for-each select="/catalog/product">
          <xsl:sort select="name"/>
          <xsl:variable name="id" select="@id"/>
          <product id="{$id}">
            <name><xsl:value-of select="name"/></name>
            <category><xsl:value-of select="category"/></category>
            <xsl:choose>
              <xsl:when test="$prices//price[@sku = $id]">
                <price><xsl:value-of select="format-number(($prices//price[@sku = $id])[1], '0.00')"/></price>
              </xsl:when>
              <xsl:otherwise><price>unknown</price></xsl:otherwise>
            </xsl:choose>
          </product>
        </xsl:for-each>
      </products>
      <orphans>
        <xsl:for-each select="$prices/prices/price">
          <xsl:variable name="sku" select="@sku"/>
          <xsl:if test="not(/catalog/product[@id = $sku])">
            <orphan sku="{$sku}"><xsl:value-of select="normalize-space(.)"/></orphan>
          </xsl:if>
        </xsl:for-each>
      </orphans>
    </merged>
  </xsl:template>

</xsl:stylesheet>