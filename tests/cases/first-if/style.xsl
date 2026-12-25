<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions">
<!-- the FIRST func:function body is placement-checked (functions.c:528 walks it BEFORE the registration at
     :560 puts the functions URI into extInfos), so the xsl:if is rejected: "element if only allowed within a
     template, variable or param", rc 5. The template never calls the function — a wrongful escape would
     answer rc 0 here, which the difftest catches. -->
<func:function name="func:a">
  <xsl:if test="a"><func:result>1</func:result></xsl:if>
  <func:result>2</func:result>
</func:function>
<xsl:template match="/"><r/></xsl:template>
</xsl:stylesheet>