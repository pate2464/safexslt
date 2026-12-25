<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- diagnosis D3: the template element carries a DEFAULT namespace declaration (the XSLT one), and the
     predicate asks for 'choose' — a name in libxslt's registered XSLT element table (transform.c:6437). If
     the unprefixed name resolves against the default ns in scope at inst, this is TRUE and doc matches. -->
<xsl:template xmlns="http://www.w3.org/1999/XSL/Transform" match="*[element-available('choose')]">
  <text>found</text>
</xsl:template>

</xsl:stylesheet>