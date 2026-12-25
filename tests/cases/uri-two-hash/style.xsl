<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- the fragment production consumes `*( pchar / "/" / "?" / "[" / "]" )` (uri-2.11.9.c:259-262), which
       stops at the SECOND '#'; the caller's whole-string check (:852) then rejects the leftover. Both sides
       fail; the message is unscored. -->
  <xsl:template match="/">
    <out><xsl:value-of select="document('data.xml#a#b')"/></out>
  </xsl:template>
</xsl:stylesheet>