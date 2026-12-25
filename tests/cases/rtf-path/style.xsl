<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
                xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:func="http://exslt.org/functions"
                extension-element-prefixes="func">

  <!-- side experiment. A `func:result` CONTENT branch stores `xmlXPathNewValueTree(container)`
       (functions.c:795), whose type is XPATH_XSLT_TREE (xpath.c:3217-3226) — a result tree fragment, NOT a
       node-set. This case asks whether a path STEP can be taken straight on one. The difftest settles the
       oracle's side — it counts a case as passing when BOTH sides fail, so a pass here means libxslt rejects
       it too (and a FAIL here would be a real divergence to file). -->

  <func:function name="func:frag">
    <func:result><e a="1">E</e></func:result>
  </func:function>

  <xsl:template match="/">
    <r><xsl:for-each select="func:frag()/*"><xsl:value-of select="name()"/></xsl:for-each></r>
  </xsl:template>

</xsl:stylesheet>