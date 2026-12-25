<xsl:stylesheet version="1.1" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="html" encoding="UTF-16" doctype-public="x"/>
  <xsl:template match="/">
    <xsl:document href="with.html" method="html" encoding="UTF-16" doctype-system="x"/>
    <xsl:document href="without.html" method="html" encoding="UTF-16"/>
    <xsl:document href="other.html" method="html" encoding="UTF-16LE" doctype-system="x"/>
    <xsl:document href="text.txt" method="text" encoding="UTF-16"><b/></xsl:document>
  </xsl:template>
</xsl:stylesheet>
