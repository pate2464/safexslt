<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- (probe P1): value-of with disable-output-escaping="yes" writes its string value RAW — transform.c:4563
     passes comp->noescape to xsltCopyTextString (:929-941 marks the text xmlStringTextNoenc) and the
     serializer writes marked text unescaped (xmlsave.c:930-937). -->
<xsl:template match="/">
  <out><xsl:value-of select="'&lt;&amp;>'" disable-output-escaping="yes"/></out>
</xsl:template>

</xsl:stylesheet>