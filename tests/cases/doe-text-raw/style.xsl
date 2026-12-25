<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- Probe P5: xsl:text with a binding-less disable-output-escaping="yes"
     marks its text children at load time (xslt.c:4945-4954 + 4977-4978) and
     the serializer writes them raw. -->
<xsl:template match="/">
  <out><xsl:text disable-output-escaping="yes">&lt;&amp;&gt;</xsl:text></out>
</xsl:template>

</xsl:stylesheet>