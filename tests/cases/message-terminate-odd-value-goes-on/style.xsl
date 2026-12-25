<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:exsl="http://exslt.org/common" extension-element-prefixes="exsl">
<xsl:template match="/">
  <xsl:message terminate="maybe">a message</xsl:message>
  <exsl:document href="after.xml"><after/></exsl:document>
</xsl:template>
</xsl:stylesheet>
