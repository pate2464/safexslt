<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:d="http://exslt.org/dates-and-times" exclude-result-prefixes="d">
  <!-- The day and the time zone of the user; no time, so that both programs answer the same. -->
  <xsl:template match="/">
    <now date="{d:date()}" day="{d:day-in-month()}" zone="{substring(d:date-time(), 20)}" zone-of-time="{substring(d:time(), 9)}"
      same="{substring(d:date-time(), 1, 10) = substring(d:date(), 1, 10)}" today="{d:difference(d:date(), d:date-time()) != ''}"/>
  </xsl:template>
</xsl:stylesheet>
