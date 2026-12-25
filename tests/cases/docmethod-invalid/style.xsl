<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- transform.c:3556-3561: an unprefixed @method that is not xml/html/text LOGS "invalid value for method:
     bar" (a WARNING — the inert `style->warnings++`) and CARRIES ON. `style->method` was already NULLed at
     :3544, so the element takes the XML branch (:3728-3729), WRITES its own file and the walk reaches the
     next element. The judge answers rc 9, EMPTY stdout and files=['bad1.xml', 'out.xml']; the old deferral
     unwound before the later element. rc-parity guard only — difftest.py:231 does not compare files on a
     both-fail case. -->
<xsl:template match="/">
  <out>
    <xt:document href="bad1.xml" method="bar"><d>d</d></xt:document>
    <xt:document href="out.xml"><d>d</d></xt:document>
  </out>
</xsl:template>
</xsl:stylesheet>