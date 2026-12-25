<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:date="http://exslt.org/dates-and-times"
  exclude-result-prefixes="date">

  <!-- the EXSLT dates-and-times module's 19 extract/format functions (date.c). Every function pops its single
       argument with xmlXPathPopString (xpath.c:2099) and answers NAN (numbers) / "" (strings) when the
       argument does not parse or has the wrong type. No-argument calls read the current clock, which is
       nondeterministic here, so they stay out of the corpus; only function-available probes them. -->
  <xsl:template match="/">
    <out>
      avail-year:     <xsl:value-of select="function-available('date:year')"/>
      avail-leap:     <xsl:value-of select="function-available('date:leap-year')"/>
      avail-date:     <xsl:value-of select="function-available('date:date')"/>
      avail-time:     <xsl:value-of select="function-available('date:time')"/>
      avail-datetime: <xsl:value-of select="function-available('date:date-time')"/>
      avail-monthname:<xsl:value-of select="function-available('date:month-name')"/>
      avail-dayname:  <xsl:value-of select="function-available('date:day-name')"/>
      avail-weekyear: <xsl:value-of select="function-available('date:week-in-year')"/>
      avail-hourday:  <xsl:value-of select="function-available('date:hour-in-day')"/>
      year-full:      <xsl:value-of select="date:year('2000-01-01')"/>
      year-datetime:  <xsl:value-of select="date:year('1999-12-31T23:59:59')"/>
      year-gyear:     <xsl:value-of select="date:year('2004')"/>
      year-gyearmonth:<xsl:value-of select="date:year('2000-02')"/>
      year-negzero:   <xsl:value-of select="date:year('-0005-02-29')"/>
      year-bad:       <xsl:value-of select="date:year('abc')"/>
      year-gday:      <xsl:value-of select="date:year('---11')"/>
      year-timeonly:  <xsl:value-of select="date:year('12:30:45')"/>
      leap-2000:      <xsl:value-of select="date:leap-year('2000-01-01')"/>
      leap-1900:      <xsl:value-of select="date:leap-year('1900-01-01')"/>
      leap-2100:      <xsl:value-of select="date:leap-year('2100-01-01')"/>
      leap-bad:       <xsl:value-of select="date:leap-year('abc')"/>
      monthname-feb:  <xsl:value-of select="date:month-name('2000-02-15')"/>
      monthname-dec:  <xsl:value-of select="date:month-name('1999-12-01')"/>
      monthname-bad:  <xsl:value-of select="date:month-name('abc')"/>
      monthinyear:    <xsl:value-of select="date:month-in-year('2000-07-04')"/>
      monthinyear-gm: <xsl:value-of select="date:month-in-year('--07--')"/>
      monthabbr-feb:  <xsl:value-of select="date:month-abbreviation('2000-02-15')"/>
      dayname-sat:    <xsl:value-of select="date:day-name('2000-01-01')"/>
      dayname-thu:    <xsl:value-of select="date:day-name('2004-01-01')"/>
      dayname-bad:    <xsl:value-of select="date:day-name('abc')"/>
      dayabbr-sat:    <xsl:value-of select="date:day-abbreviation('2000-01-01')"/>
      dayinmonth:     <xsl:value-of select="date:day-in-month('2000-01-31')"/>
      dayinyear:      <xsl:value-of select="date:day-in-year('2000-12-31')"/>
      dayinweek-sat:  <xsl:value-of select="date:day-in-week('2000-01-01')"/>
      dayofweekmonth: <xsl:value-of select="date:day-of-week-in-month('2000-01-15')"/>
      weekyear-2004:  <xsl:value-of select="date:week-in-year('2004-01-01')"/>
      weekyear-1999:  <xsl:value-of select="date:week-in-year('1999-01-02')"/>
      weekmonth:      <xsl:value-of select="date:week-in-month('2000-01-15')"/>
      date-part:      <xsl:value-of select="date:date('2000-01-01T12:30:45')"/>
      date-part-d:    <xsl:value-of select="date:date('2000-01-01')"/>
      date-part-bad:  <xsl:value-of select="date:date('abc')"/>
      time-part:      <xsl:value-of select="date:time('2000-01-01T12:30:45')"/>
      time-only:      <xsl:value-of select="date:time('12:30:45')"/>
      time-part-bad:  <xsl:value-of select="date:time('abc')"/>
      hourday:        <xsl:value-of select="date:hour-in-day('2000-01-01T12:30:45')"/>
      hourday-nodate: <xsl:value-of select="date:hour-in-day('2000-01-01')"/>
      minutehour:     <xsl:value-of select="date:minute-in-hour('2000-01-01T12:30:45')"/>
      secondminute:   <xsl:value-of select="date:second-in-minute('12:30:45')"/>
      node-date:      <xsl:value-of select="date:year(//d)"/>
      node-bad:       <xsl:value-of select="date:year(//bad)"/>
    </out>
  </xsl:template>

</xsl:stylesheet>