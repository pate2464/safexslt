<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- attributes.c:1178-1185, the unbound-prefix twin of :1170-1175: LOG AND RETURN, so the walk goes ON and
     the LATER xt:document STILL WRITES out.xml. The C's text says "use-attribute-set" (SINGULAR) — kept for
     fidelity. The judge answers rc 9, EMPTY stdout and files=['out.xml']; an Err unwind wrote NOTHING.
     rc-parity guard only — difftest.py:231 does not compare files on a both-fail case, so the unit test is
     the real pin. -->
<xsl:template match="/">
  <r><xsl:element name="e" use-attribute-sets="zz:t"><k>1</k></xsl:element>
  <xt:document href="out.xml"><d>d</d></xt:document></r>
</xsl:template>
</xsl:stylesheet>