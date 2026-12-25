<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- libxml2's `parser error :` block on the INPUT road.

     The stylesheet is well-formed, so the run reaches xsltproc.c:874-878, where
     a NULL `xmlReadFile` answer prints `unable to parse %s` and exits 6. The
     INPUT's own parse failure prints libxml2's block FIRST, because the handler
     runs while the read runs:

       input.xml:2: parser error : Premature end of data in tag unclosed line 1
       <the empty source line>
       ^

     parser.c:9712-9719 raises XML_ERR_TAG_NOT_FINISHED with the RAW name and the
     line the element was pushed on (`unclosed`, line 1), and `cur` is at EOF —
     the buffer's NUL — so the window is EMPTY and the caret is at column 0.

     Judge: rc 6 on both sides, so the difftest is vacuous — the block is stderr-only. -->
<xsl:template match="/"><out><xsl:value-of select="."/></out></xsl:template>
</xsl:stylesheet>