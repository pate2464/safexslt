<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:xt="http://www.jclark.com/xt"
                extension-element-prefixes="xt">
<!-- transform.c:3509+ -- `version` is read through the SAME AVT path, so a
     failing template fails the transform even though the attribute only
     feeds the serializer. -->
<xsl:template match="/">
  <out><xt:document href="../../../target/avt2-doc-ser.xml" version="{1 +}">hello</xt:document></out>
</xsl:template>

</xsl:stylesheet>
