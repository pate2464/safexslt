<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- `//./.` — a non-final self step is skipped and the descendant flag survives,
     so the final `.` still becomes the single ANY_NODE step (pattern.c:1668-1666)
     and the whole expression is the document-order walk. -->
<xsl:template match="/">
  <out><xsl:copy-of select="//./."/></out>
</xsl:template>

</xsl:stylesheet>