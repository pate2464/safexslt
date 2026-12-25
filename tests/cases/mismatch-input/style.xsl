<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- the same mismatch block on the INPUT road (rc 6).

     The stylesheet is well-formed, so the run reaches xsltproc.c:874-878, where
     a NULL `xmlReadFile` answer prints `unable to parse %s` and exits 6. The
     INPUT's own parse failure prints libxml2's block FIRST, because the handler
     runs while the read runs:

       input.xml:1: parser error : Opening and ending tag mismatch: a line 1 and b
       <r><a></b></r>
                 ^

     Probe B9 is BYTE-MATCH on all four stderr lines. rc 6 on both sides, so the difftest is vacuous - the
     block is stderr-only. -->
<xsl:template match="/">
  <out><xsl:value-of select="."/></out>
</xsl:template>
</xsl:stylesheet>