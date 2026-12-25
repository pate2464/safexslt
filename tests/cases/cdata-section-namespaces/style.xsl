<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:q="urn:q">
  <xsl:output cdata-section-elements="q:script script style"/>
  <xsl:template match="/">
    <r>
      <q:script>ns &amp; content</q:script>
      <script>plain &amp; content</script>
      <q:style>namespaced style, listed name-only</q:style>
      <style>plain style</style>
    </r>
  </xsl:template>
</xsl:stylesheet>