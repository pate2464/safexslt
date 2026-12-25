<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output cdata-section-elements="script style"/>
  <xsl:template match="/">
    <result>
      <script>a &amp;&amp; b<xsl:value-of select="doc/@t"/>]]&gt;c</script>
      <style>styled &amp; content</style>
      <script><xsl:value-of select="doc/@missing"/></script>
      <other>escaped &amp; content</other>
      <xsl:value-of select="'tail &amp; more'"/>
    </result>
  </xsl:template>
</xsl:stylesheet>