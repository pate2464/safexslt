<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:exsl="http://exslt.org/common"
                extension-element-prefixes="exsl">
  <!-- road H: an EMPTY href reaches the URL-computation arm, which carries the runtime-error context line
       (transform.c:3479-3485 via xsltutils.c:780). Both sides fail rc 9, stdout empty. -->
  <xsl:template match="/">
    <out><exsl:document href=""><ok/></exsl:document></out>
  </xsl:template>
</xsl:stylesheet>