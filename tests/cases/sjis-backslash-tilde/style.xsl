<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- SHIFT_JIS output: the single bytes 0x5C and 0x7E belong to the YEN SIGN
       and the OVERLINE in the Windows charmap (the JIS X 0201 shape), so the
       ASCII BACKSLASH and TILDE have no entry there and come back as decimal
       character references; Linux's charmap keeps them as the ASCII identity.
       The yen and the overline themselves map to 5C/7E on BOTH platforms. One
       case pins the difference: it passes on both platforms only if each emits
       its own shape. -->
  <xsl:output method="xml" encoding="SHIFT_JIS" omit-xml-declaration="yes" indent="no"/>
  <xsl:template match="/">
    <out><xsl:value-of select="//doc"/></out>
  </xsl:template>
</xsl:stylesheet>