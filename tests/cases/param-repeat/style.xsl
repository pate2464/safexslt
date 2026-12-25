<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- a REPEAT -param reaches BOTH arms: :1527-1531 from xmlHashLookup2 and :1660-1665 from xmlHashAddEntry2.
     The C logs at :1530, CARRIES ON through the evaluation, and then xmlHashAddEntry2 finds the existing
     entry with `update == 0` (hash.c:417 -> :438-446): it returns 0, xmlHashAddEntry2 turns that into -1,
     :1662 FREES the new elem and :1663 logs the pair a SECOND time. Our side printed the pair ONCE and wrote
     NOTHING. rc-parity guard only — difftest.py:231 does not compare files on a both-fail case, so the unit
     test is the real pin. -->
<xsl:param name="a" select="'decl'"/>
<xsl:template match="/">
  <xt:document href="out.xml"><v><xsl:value-of select="$a"/></v></xt:document>
</xsl:template>
</xsl:stylesheet>