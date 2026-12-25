<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions">
<!-- number dispatch order (preproc.c:2263-2265) — the placement check runs FIRST, then xsltNumberComp. For
     the one offending xsl:number the placement pair precedes its broken-pattern payload (count="c["). Both
     sides fail (rc 5); the case still guards a false escape, which answers rc 0 here. -->
<xsl:template match="a[">
  <r/>
</xsl:template>
<func:function name="func:total">
  <xsl:number count="c["/>
  <func:result>1</func:result>
</func:function>
</xsl:stylesheet>