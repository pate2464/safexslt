<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- a fragment that is EMPTY ("data.xml#") and a fragment whose scheme is not an XPointer scheme.
       functions.c:307-312 strips the fragment off the URI and xmlSaveUri's the remainder, so the FILE still
       loads; :149-190 then evaluates the fragment and pushes an EMPTY node-set when nothing is selected —
       count() is 0 and string() is "", never a transform error. No tests/cases case reached a bare "#" or an
       unknown scheme. -->
  <xsl:template match="/">
    <r>
      <empty-count><xsl:value-of select="count(document('data.xml#'))"/></empty-count>
      <empty-str>[<xsl:value-of select="string(document('data.xml#'))"/>]</empty-str>
      <unknown-scheme><xsl:value-of select="count(document('data.xml#nosuchscheme(1)'))"/></unknown-scheme>
      <whole><xsl:value-of select="count(document('data.xml'))"/></whole>
      <whole-str><xsl:value-of select="string(document('data.xml'))"/></whole-str>
    </r>
  </xsl:template>
</xsl:stylesheet>