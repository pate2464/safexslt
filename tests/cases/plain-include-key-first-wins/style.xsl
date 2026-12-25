<?xml version="1.0"?>
<!-- Duplicate key NAMES are allowed and the FIRST declaration in `style->keys` order builds the table
     (keys.c:405 keeps the provided order; xsltInitDocKeyTable keys.c:514-527 runs every same-named definition
     and xsltInitCtxtKey reuses the table the first one built, :735-750). An included root's keys land in that
     list at the xsl:include element's DOCUMENT-ORDER position, so the include's `@a` wins over the
     principal's own `@b` written after it. Appending the include's keys at the END (what the engine-start
     walk used to do) let the principal win and printed "0". Stdout-observable: the judge answers 1. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:include href="inc.xsl"/>
  <xsl:key name="k" match="i" use="@b"/>
  <xsl:template match="/">
    <out><xsl:value-of select="count(key('k','1'))"/></out>
  </xsl:template>
</xsl:stylesheet>