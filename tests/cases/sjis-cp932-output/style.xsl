<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- `cp932` resolves on the OUTPUT side too (probe cp932_focus.py — the kanji are transcoded to Shift_JIS,
       not left as UTF-8). It reaches the handler through the `from_name` fallback, not `shift_jis_name`. -->
  <xsl:output method="xml" encoding="cp932" omit-xml-declaration="yes" indent="no"/>
  <xsl:template match="/">
    <out><xsl:value-of select="//doc"/></out>
  </xsl:template>
</xsl:stylesheet>