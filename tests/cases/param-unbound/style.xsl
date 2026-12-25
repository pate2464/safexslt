<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- variables.c:1510-1517, the SAME class on the prefixed road: `-param zz:foo` has a prefix that is not
     bound, so the arm logs "user param : no namespace bound to prefix zz" and CARRIES ON with href left NULL
     — the entry lands in ctxt->globalVars under the LOCAL name 'foo'. -->
<xsl:param name="foo" select="'decl'"/>
<xsl:template match="/">
  <xt:document href="out.xml"><v><xsl:value-of select="$foo"/></v></xt:document>
</xsl:template>
</xsl:stylesheet>