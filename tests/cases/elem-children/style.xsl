<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- the FALL-THROUGH discriminator for transform.c:4186-4199: a plain return would skip the sequence
     constructor, so the write INSIDE the failing element's children would never run. The judge answers rc 9,
     EMPTY stdout and files=['out.xml'] — the children DO run. rc-parity guard only — difftest.py:231 does not
     compare files on a both-fail case. -->
<xsl:template match="/">
  <out><xsl:element name="{'zz:b'}">
    <xt:document href="out.xml"><d>d</d></xt:document>
  </xsl:element></out>
</xsl:template>
</xsl:stylesheet>