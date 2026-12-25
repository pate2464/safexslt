<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:axsl="http://www.w3.org/1999/XSL/TransformAlias">
  <xsl:namespace-alias stylesheet-prefix="axsl" result-prefix="xsl"/>
  <xsl:template match="/r">
    <axsl:stylesheet>
      <axsl:template match="c"/>
    </axsl:stylesheet>
  </xsl:template>
</xsl:stylesheet>