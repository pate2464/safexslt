<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:exsl="http://exslt.org/common">

  <!-- Soak stylesheet: an invoice in, a printed invoice out. The line totals
       are accumulated through an exsl:node-set fragment — the classic XSLT 1.0
       way to sum per-item products, which XPath 1.0 cannot express in one
       sum() — and every amount is formatted with format-number. -->

  <xsl:output method="xml" indent="yes"/>

  <xsl:template match="/invoice">
    <xsl:variable name="lines">
      <xsl:for-each select="item">
        <line sku="{@sku}" total="{format-number(qty * price, '0.00')}"/>
      </xsl:for-each>
    </xsl:variable>
    <xsl:variable name="subtotal" select="sum(exsl:node-set($lines)/line/@total)"/>
    <xsl:variable name="net" select="$subtotal * (1 - terms/@discount div 100)"/>
    <xsl:variable name="tax" select="$net * terms/@tax"/>

    <invoice-out number="{@number}" date="{@date}" currency="{@currency}">
      <bill-to>
        <name><xsl:value-of select="customer/name"/></name>
        <city><xsl:value-of select="customer/city"/></city>
      </bill-to>
      <items>
        <xsl:for-each select="item">
          <xsl:sort select="@sku"/>
          <item sku="{@sku}" qty="{@qty}" unit-price="{format-number(price, '0.00')}">
            <description><xsl:value-of select="normalize-space(.)"/></description>
            <line-total><xsl:value-of select="format-number(qty * price, '0.00')"/></line-total>
          </item>
        </xsl:for-each>
      </items>
      <totals>
        <subtotal><xsl:value-of select="format-number($subtotal, '0.00')"/></subtotal>
        <discount><xsl:value-of select="format-number($subtotal - $net, '0.00')"/></discount>
        <tax><xsl:value-of select="format-number($tax, '0.00')"/></tax>
        <total-due><xsl:value-of select="format-number($net + $tax, '0.00')"/></total-due>
      </totals>
    </invoice-out>
  </xsl:template>

</xsl:stylesheet>