<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions">
<!-- a func registered BEFORE an include exempts the included file's function bodies — the included style is
     parsed with the PARENT's accumulated ext-state (imports.c:265 include parses into the parent style), so
     the functions URI is already in extInfos when the included file's func body is walked. rc 0, stdout
     compared (non- vacuous) — a broken base-state thread-down answers rc 5 here. The funcs are never CALLED
     (an undeclared prefix breaks the func:result dispatch at runtime — functions.c:475). -->
<func:function name="func:zero"><func:result select="'0'"/></func:function>
<xsl:include href="incfunc.xsl"/>
<xsl:template match="/">
  <r/>
</xsl:template>
</xsl:stylesheet>