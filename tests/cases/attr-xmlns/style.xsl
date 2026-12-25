<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- attributes.c:864-869 is the same LOG-ONLY class: a DYNAMIC name of "xmlns" logs "xsl:attribute: The
     effective name 'xmlns' is not allowed." and `goto error` lands on attributes.c:1101-1102, a plain
     `return`. The pair raises the state only, so the walk goes ON and the LATER xt:document STILL WRITES
     out.xml. The judge answers rc 9, EMPTY stdout and files=['out.xml']; an Err unwind wrote NOTHING.
     rc-parity guard only — difftest.py:231 skips the file comparison on a both-fail case. -->
<xsl:template match="/">
  <r><a><xsl:attribute name="{'xmlns'}">v</xsl:attribute>text</a>
  <xt:document href="out.xml"><d>d</d></xt:document></r>
</xsl:template>
</xsl:stylesheet>