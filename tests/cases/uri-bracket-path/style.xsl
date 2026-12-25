<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- '[' and ']' are allowed in the FRAGMENT only (uri-2.11.9.c:259-261, "used very broadly for xpointer
       scheme selection"), NOT in a path segment — ISA_PCHAR (:198-200) excludes them, so `da[ta.xml` leaves
       the cursor at the bracket and the whole-string check (:852) rejects it. Both sides fail; the message is
       unscored. -->
  <xsl:template match="/">
    <out><xsl:value-of select="document('da[ta.xml')"/></out>
  </xsl:template>
</xsl:stylesheet>