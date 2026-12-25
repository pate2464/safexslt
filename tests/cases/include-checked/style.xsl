<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- with NO func registered before the include, the included file's function body IS placement-checked, and
     the pair names incfunc.xsl line 4 element if (the context line uses the included file's URL —
     imports.c:265 parses into the parent style, but the node keeps its own document URL for diagnostics). The
     funcs are never CALLED (an undeclared prefix breaks the func:result dispatch at runtime —
     functions.c:475). Both sides fail (rc 5); the case still guards a false escape, which answers rc 0 here. -->
<xsl:include href="incfunc.xsl"/>
<xsl:template match="/">
  <r/>
</xsl:template>
</xsl:stylesheet>