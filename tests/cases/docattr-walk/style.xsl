<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:xt="http://www.jclark.com/xt"
    exclude-result-prefixes="xt"
    extension-element-prefixes="xt">
<!-- transform.c:3592/:3609/:3626: the three WARNING arms for @standalone, @indent and @omit-xml-declaration.
     Each LOGS "invalid value for …" (inert `style->warnings++`) and CARRIES ON, so the fresh style keeps its
     default, the element WRITES its own file as plain XML and the walk reaches the next element. Three pairs,
     in read order (:3583 standalone, :3600 indent, :3616 omit-xml-declaration). The judge answers rc 9, EMPTY
     stdout and files=['c.xml', 'out.xml']; the old deferral unwound before the later element. rc-parity guard
     only — difftest.py:231 does not compare files on a both-fail case. -->
<xsl:template match="/">
  <out>
    <xt:document href="c.xml" standalone="maybe" indent="maybe"
                omit-xml-declaration="maybe"><d>d</d></xt:document>
    <xt:document href="out.xml"><d>d</d></xt:document>
  </out>
</xsl:template>
</xsl:stylesheet>