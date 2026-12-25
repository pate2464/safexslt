<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- A big table with bands, group totals and a cross table. -->
<xsl:output method="html" indent="no"/>
<xsl:decimal-format name="money" decimal-separator="," grouping-separator="."/>
<xsl:key name="region" match="row" use="@region"/>
<xsl:key name="cell" match="row" use="concat(@region, '/', @product)"/>
<xsl:key name="product" match="row" use="@product"/>
<xsl:template name="total">
  <xsl:param name="rows"/>
  <xsl:param name="sum" select="0"/>
  <xsl:choose>
    <xsl:when test="$rows">
      <xsl:call-template name="total">
        <xsl:with-param name="rows" select="$rows[position() &gt; 1]"/>
        <xsl:with-param name="sum" select="$sum + $rows[1]/@units * $rows[1]/@price"/>
      </xsl:call-template>
    </xsl:when>
    <xsl:otherwise><xsl:value-of select="format-number($sum, '#.##0,00', 'money')"/></xsl:otherwise>
  </xsl:choose>
</xsl:template>
<xsl:template match="/sales">
  <xsl:variable name="products" select="row[generate-id() = generate-id(key('product', @product)[1])]"/>
  <table>
    <tr><th>region</th>
      <xsl:for-each select="$products"><xsl:sort select="@product"/><th><xsl:value-of select="@product"/></th></xsl:for-each>
      <th>total</th></tr>
    <xsl:for-each select="row[generate-id() = generate-id(key('region', @region)[1])]">
      <xsl:sort select="@region"/>
      <xsl:variable name="region" select="@region"/>
      <tr><th><xsl:value-of select="$region"/></th>
        <xsl:for-each select="$products"><xsl:sort select="@product"/>
          <td><xsl:value-of select="sum(key('cell', concat($region, '/', @product))/@units)"/></td>
        </xsl:for-each>
        <td><xsl:call-template name="total"><xsl:with-param name="rows" select="key('region', $region)"/></xsl:call-template></td>
      </tr>
    </xsl:for-each>
  </table>
  <table>
    <xsl:for-each select="row">
      <xsl:sort select="@units" data-type="number" order="descending"/>
      <xsl:sort select="@id"/>
      <tr class="band{position() mod 2}"><td><xsl:number value="position()" format="001"/></td>
        <td><xsl:value-of select="@id"/></td><td><xsl:value-of select="@product"/></td>
        <td><xsl:value-of select="@units"/></td><td><xsl:value-of select="format-number(@price, '#0,00', 'money')"/></td></tr>
    </xsl:for-each>
  </table>
</xsl:template>
</xsl:stylesheet>
