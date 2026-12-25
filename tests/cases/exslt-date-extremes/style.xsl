<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:date="http://exslt.org/dates-and-times"
  exclude-result-prefixes="date">

  <!-- the EXTREME-VALUE overflow bounds. libexslt's exsltDateVal.year / exsltDateDurVal.day are `long` —
       32-BIT on the Windows oracle — so every overflow guard in date.c is 32-bit and a value past it makes
       the C return NULL (the empty string) or NAN. These shapes sit exactly on each bound; the oracle (real
       xsltproc, libxslt 1.1.45) verifies every line. All deterministic (no current-time calls). -->
  <xsl:output method="text"/>
  <xsl:template match="/">
<!-- exsltDateDuration (date.c:3115): days vs LONG_MAX -->
dur-max-1:  [<xsl:value-of select="date:duration(2147483646 * 86400)"/>]
dur-max:    [<xsl:value-of select="date:duration(2147483647 * 86400)"/>]
dur-max+1:  [<xsl:value-of select="date:duration(2147483648 * 86400)"/>]
dur-huge:   [<xsl:value-of select="date:duration(4.6E18)"/>]
dur-negmax: [<xsl:value-of select="date:duration(-2147483648 * 86400)"/>]
<!-- _exsltDateParseDuration (date.c:1001-1083) -->
parse-max:  [<xsl:value-of select="date:add-duration('P2147483647D','P0D')"/>]
parse-over: [<xsl:value-of select="date:add-duration('P2147483648D','P0D')"/>]
parse-y-max:[<xsl:value-of select="date:add-duration('P178956970Y','P0D')"/>]
parse-y-ov: [<xsl:value-of select="date:add-duration('P178956971Y','P0D')"/>]
parse-12:   [<xsl:value-of select="date:add-duration('P100000000000D','P0D')"/>]
parse-18:   [<xsl:value-of select="date:add-duration('P999999999999999999D','P0D')"/>]
<!-- _exsltDateAddDurCalc (date.c:1752-1770) -->
adddur-over:[<xsl:value-of select="date:add-duration('P2147483647D','P1D')"/>]
adddur-ok:  [<xsl:value-of select="date:add-duration('P2147483646D','P1D')"/>]
adddur-sc:  [<xsl:value-of select="date:add-duration('P2147483646DT50000S','P1DT50000S')"/>]
adddur-sc1: [<xsl:value-of select="date:add-duration('P2147483645DT50000S','P1DT50000S')"/>]
<!-- _exsltDateAdd (date.c:1569, 1620, 1634) -->
add-carry:  [<xsl:value-of select="date:add('2147483639-01-01','P100Y')"/>]
add-carry8: [<xsl:value-of select="date:add('2147483639-01-01','P8Y')"/>]
add-seam:   [<xsl:value-of select="date:add('2147483639-12-01','P2953D')"/>]
add-seam1:  [<xsl:value-of select="date:add('2147483639-12-01','P2952D')"/>]
add-min-c:  [<xsl:value-of select="date:add('-2147483639-01-01','-P100Y')"/>]
add-min-c8:[<xsl:value-of select="date:add('-2147483639-01-01','-P8Y')"/>]
add-min-s:  [<xsl:value-of select="date:add('-2147483638-01-01','-P3500D')"/>]
add-min-s1: [<xsl:value-of select="date:add('-2147483638-01-01','-P1000D')"/>]
<!-- _exsltDateDifference (date.c:1706 LONG_MAX/24, 1716 LONG_MAX/731) -->
diff-24:    [<xsl:value-of select="date:difference('89478485-01-01','2000-01-01')"/>]
diff-731:   [<xsl:value-of select="date:difference('2937735-01-01','2000-01-01')"/>]
diff-731ok: [<xsl:value-of select="date:difference('2937734-01-01','2000-01-01')"/>]
diff-n24:   [<xsl:value-of select="date:difference('-89478485-01-01','2000-01-01')"/>]
diff-gy:    [<xsl:value-of select="date:difference('89478485','2000')"/>]
diff-gyok:  [<xsl:value-of select="date:difference('89478484','2000')"/>]
<!-- _exsltDateParseGYear (date.c:207): YEAR_MAX / 10 = 214748364 -->
year-10:    [<xsl:value-of select="date:year('1234567890')"/>]
year-11:    [<xsl:value-of select="date:year('12345678901')"/>]
date-10:    [<xsl:value-of select="date:date('1234567890-01-01')"/>]
date-11:    [<xsl:value-of select="date:date('12345678901-01-01')"/>]
date-2b31:  [<xsl:value-of select="date:date('2147483647-01-01')"/>]
  </xsl:template>

</xsl:stylesheet>