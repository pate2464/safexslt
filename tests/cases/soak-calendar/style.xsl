<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:date="http://exslt.org/dates-and-times" exclude-result-prefixes="date">
<!-- A list of events by month: EXSLT dates, durations and names of days. -->
<xsl:output method="html" indent="yes" encoding="UTF-8"/>
<xsl:key name="by-month" match="event" use="date:month-in-year(@start)"/>
<xsl:template match="/calendar">
  <html><head><title><xsl:value-of select="@name"/></title></head><body>
    <xsl:for-each select="event[generate-id() = generate-id(key('by-month', date:month-in-year(@start))[1])]">
      <xsl:sort select="date:month-in-year(@start)" data-type="number"/>
      <h2><xsl:value-of select="concat(date:month-name(@start), ' ', date:year(@start))"/></h2>
      <ul>
        <xsl:apply-templates select="key('by-month', date:month-in-year(@start))">
          <xsl:sort select="@start"/>
        </xsl:apply-templates>
      </ul>
    </xsl:for-each>
    <p>Total: <xsl:value-of select="date:sum(event/@length)"/></p>
  </body></html>
</xsl:template>
<xsl:template match="event">
  <li class="{date:day-abbreviation(@start)}">
    <b><xsl:value-of select="title"/></b>
    <xsl:text> from </xsl:text>
    <xsl:value-of select="date:time(@start)"/>
    <xsl:text> to </xsl:text>
    <xsl:value-of select="date:add(@start, @length)"/>
    <xsl:if test="date:leap-year(@start)"> (leap year)</xsl:if>
    <xsl:text>, week </xsl:text>
    <xsl:value-of select="date:week-in-year(@start)"/>
    <xsl:text>, </xsl:text>
    <xsl:value-of select="date:difference(/calendar/@from, @start)"/>
    <xsl:text> after the start</xsl:text>
  </li>
</xsl:template>
</xsl:stylesheet>
