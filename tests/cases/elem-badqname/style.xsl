<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- transform.c:4096-4101 is the xsl:element twin of attributes.c:854-859: LOG AND FALL-THROUGH ("we fall
     through to catch any further errors, if possible"). The name "zz:" prints BOTH pairs — the invalid-QName
     pair AND then :4186-4199's unbound-prefix pair, since xsltSplitQName yields name "" and prefix "zz". The
     judge answers rc 9, EMPTY stdout and files=['out.xml']; an Err unwind wrote NOTHING. rc-parity guard only
     — difftest.py:231 does not compare files on a both-fail case. -->
<xsl:template match="/">
  <out><xsl:element name="{'zz:'}"><k>1</k></xsl:element>
  <xt:document href="out.xml"><d>d</d></xt:document></out>
</xsl:template>
</xsl:stylesheet>