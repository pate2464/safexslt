<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:date="http://exslt.org/dates-and-times"
  exclude-result-prefixes="date">

  <!-- the EXSLT dates-and-times module's 6 arithmetic functions (date.c). add/add-duration/difference take
       exactly 2 string args; duration/seconds take 0 or 1; sum takes a NODE-SET of duration strings. All
       deterministic (no current-time calls). The oracle (libxslt) verifies every line. -->
  <xsl:output method="text"/>
  <xsl:template match="/">add-d:      <xsl:value-of select="date:add('2000-01-01','P1D')"/>
add-dt:     <xsl:value-of select="date:add('2000-01-01T01:01:00Z','PT60S')"/>
add-leap:   <xsl:value-of select="date:add('2000-02-29','PT86400S')"/>
add-negday: <xsl:value-of select="date:add('2000-01-01','-PT86400S')"/>
add-seam:   <xsl:value-of select="date:add('-0001-12-31T23:59:59','PT1S')"/>
add-seam2:  <xsl:value-of select="date:add('0001-01-01T00:00:00','-PT1S')"/>
add-gm-bad: <xsl:value-of select="date:add('--10-29','PT60S')"/>
add-dur-bad:<xsl:value-of select="date:add('2000-01-01','abc')"/>
add-tz:     <xsl:value-of select="date:add('2016-04-28T18:02:44+02:00','P1D')"/>
adddur-0:   <xsl:value-of select="date:add-duration('P1Y','-P1Y')"/>
adddur-y:   <xsl:value-of select="date:add-duration('P10Y','P45M')"/>
adddur-ind: <xsl:value-of select="date:add-duration('P1M','-P1D')"/>
adddur-bad: <xsl:value-of select="date:add-duration('2001','-P1Y')"/>
diff-gy:    <xsl:value-of select="date:difference('2000','1999')"/>
diff-gm:    <xsl:value-of select="date:difference('1999-12','2000-01')"/>
diff-d:     <xsl:value-of select="date:difference('1999-12-31','2000-01-01')"/>
diff-neg:   <xsl:value-of select="date:difference('-0002-01-05','0001-01-04')"/>
diff-t:     <xsl:value-of select="date:difference('1970-01-01T05:04:03','1970-01-01T04:03:02')"/>
diff-tz:    <xsl:value-of select="date:difference('2016-04-28T17:59:30+02:00','2016-04-28T17:59:30+04:00')"/>
diff-bad:   <xsl:value-of select="date:difference('2000-01-01T05:00:03','---01')"/>
dur-60:     <xsl:value-of select="date:duration('60')"/>
dur-day:    <xsl:value-of select="date:duration('86400')"/>
dur-frac:   <xsl:value-of select="date:duration('86400.5')"/>
dur-neg:    <xsl:value-of select="date:duration('-60')"/>
dur-nan:    <xsl:value-of select="date:duration('abc')"/>
sec-dur:    <xsl:value-of select="date:seconds('PT10M')"/>
sec-neg:    <xsl:value-of select="date:seconds('-P10D')"/>
sec-epoch:  <xsl:value-of select="date:seconds('1970-01-01T00:00:01')"/>
sec-2001:   <xsl:value-of select="date:seconds('2001')"/>
sec-mon:    <xsl:value-of select="date:seconds('P10Y')"/>
sec-time:   <xsl:value-of select="date:seconds('10:31:07')"/>
sum-3:      <xsl:value-of select="date:sum(//d[@k='sum3']/@dur)"/>
sum-ind:    <xsl:value-of select="date:sum(//d[@k='sumind']/@dur)"/>
sum-empty:  <xsl:value-of select="date:sum(//d[@k='empty']/@dur)"/>
</xsl:template>

</xsl:stylesheet>