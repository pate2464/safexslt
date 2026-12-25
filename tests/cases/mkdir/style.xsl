<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:exsl="http://exslt.org/common"
                extension-element-prefixes="exsl">
  <!-- road H: a WRITE road. xsltCheckWrite CREATES the missing "sub" directory (security.c:289-338), so the
       write SUCCEEDS rc 0 and the file lands in the CWD-relative path. SCORED: both sides write sub/w.xml. -->
  <xsl:template match="/">
    <out><exsl:document href="sub/w.xml"><ok>written</ok></exsl:document></out>
  </xsl:template>
</xsl:stylesheet>