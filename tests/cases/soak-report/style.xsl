<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <!-- Soak stylesheet: sales orders in, an HTML report out. Muenchian grouping
       by region (xsl:key + the union-count predicate), regions sorted by name,
       the orders inside a region by amount descending, a grand total at the
       end. -->

  <xsl:output method="html" indent="yes"/>
  <xsl:key name="by-region" match="order" use="@region"/>

  <xsl:template match="/">
    <html>
      <head><title>Sales report</title></head>
      <body>
        <h1>Sales by region</h1>
        <table border="1">
          <xsl:for-each select="sales/order[count(. | key('by-region', @region)[1]) = 1]">
            <xsl:sort select="@region"/>
            <tr class="region-head">
              <td colspan="2"><xsl:value-of select="@region"/>: <xsl:value-of select="count(key('by-region', @region))"/> orders</td>
            </tr>
            <xsl:for-each select="key('by-region', @region)">
              <xsl:sort select="amount" data-type="number" order="descending"/>
              <tr class="order">
                <td><xsl:value-of select="date"/></td>
                <td><xsl:value-of select="product"/> - <xsl:value-of select="format-number(amount, '0.00')"/></td>
              </tr>
            </xsl:for-each>
          </xsl:for-each>
        </table>
        <p class="total">All regions: <xsl:value-of select="format-number(sum(sales/order/amount), '0.00')"/></p>
      </body>
    </html>
  </xsl:template>

</xsl:stylesheet>