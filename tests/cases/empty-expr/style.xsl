<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- control — the accumulator's two arms differ. An expression that converts to "" takes attrvt.c:396-398's
     `ret = tmp` arm, which DOES start a NULL accumulator with an empty string, so `foo="{$e}"` yields foo=""
     and the site is fine. A LITERAL chunk goes through `xmlStrcat` instead (xmlstring.c:427-428, `len == 0`
     returns `cur`), so the empty NULL placeholder attrvt.c:292-299 pushes between two expressions can never
     start one. Both sides succeed, so this case is scored. -->
<xsl:variable name="e" select="''"/>

<xsl:template match="/">
  <out a="{$e}" b="{$e}tail" c="head{$e}"/>
</xsl:template>

</xsl:stylesheet>