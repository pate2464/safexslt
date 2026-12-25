<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- templates.c:318-323 is the same LOG-ONLY class as :364-367 but a RETURN: the `goto exit` (:322) lands on
     the cleanup label (:375-379), a plain `return` of what was accumulated, and :321 appends the rest of the
     value FROM the '{' first — so href="a{b" yields "a{b" and the file IS written. The judge answers rc 9,
     EMPTY stdout and files=['a{b', 'out.xml']; an Err unwind wrote NOTHING. The two arms are NOT the same
     control flow: :319 returns, :365 carries on inside the scan loop. This case is an rc-parity guard only —
     difftest.py:231 does not compare files on a both-fail case, so the unit test is the real pin. -->
<xsl:template match="/">
  <r><xt:document href="a{b">x</xt:document>
  <xt:document href="out.xml"><d>d</d></xt:document></r>
</xsl:template>
</xsl:stylesheet>