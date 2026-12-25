<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
  <res><xsl:document href="out.xml" cdata-section-elements="zz:a good bb:c">body</xsl:document></res>
</xsl:template>
</xsl:stylesheet>