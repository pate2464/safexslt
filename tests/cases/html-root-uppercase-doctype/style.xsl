<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:exsl="http://exslt.org/common" extension-element-prefixes="exsl">
  <xsl:output doctype-public="-//W3C//DTD HTML 4.01//EN" doctype-system="http://www.w3.org/TR/html4/strict.dtd"/>
  <xsl:template match="/">
    <exsl:document href="implicit.html" version="4.0"><HTML><BODY/></HTML></exsl:document>
    <exsl:document href="asked.html" method="html" version="4.0"><HTML><BODY/></HTML></exsl:document>
    <HTML><BODY>t</BODY></HTML>
  </xsl:template>
</xsl:stylesheet>
