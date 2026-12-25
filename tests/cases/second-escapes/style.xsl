<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions">
<!-- the FIRST func registers (functions.c:560, AFTER its body walk), so the functions URI sits in extInfos
     and the SECOND function's body exempts every instruction (preproc.c:141-144 — the ancestor func element's
     href is looked up there): the xsl:if in func:b's body is NOT rejected. rc 0, stdout compared
     (non-vacuous) — a broken registration escape answers rc 5 here instead. The functions are never CALLED
     (an undeclared prefix breaks the func:result dispatch at runtime — functions.c:475), so the load alone is
     the witness. -->
<func:function name="func:zero"><func:result select="'0'"/></func:function>
<func:function name="func:b"><xsl:if test="false()"/><func:result select="'3'"/></func:function>
<xsl:template match="/">
  <r/>
</xsl:template>
</xsl:stylesheet>