<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:str="http://exslt.org/strings" exclude-result-prefixes="str">
<!-- Lines of comma-separated text become records: EXSLT strings. -->
<xsl:output method="xml" indent="yes"/>
<xsl:template match="/export">
  <records>
    <xsl:variable name="names" select="str:tokenize(head, ',')"/>
    <xsl:for-each select="str:split(normalize-space(body), ' | ')">
      <xsl:variable name="fields" select="str:split(., ',')"/>
      <record n="{position()}">
        <xsl:for-each select="$names">
          <xsl:variable name="at" select="position()"/>
          <xsl:element name="{.}"><xsl:value-of select="$fields[$at]"/></xsl:element>
        </xsl:for-each>
        <label><xsl:value-of select="str:align($fields[1], '..........', 'right')"/></label>
        <link><xsl:value-of select="concat('/find?q=', str:encode-uri($fields[2], true()))"/></link>
      </record>
    </xsl:for-each>
    <rule><xsl:value-of select="str:padding(24, '-=')"/></rule>
    <all><xsl:value-of select="str:concat(str:tokenize(head, ','))"/></all>
    <clean><xsl:value-of select="str:replace(note, 'old', 'new')"/></clean>
  </records>
</xsl:template>
</xsl:stylesheet>
