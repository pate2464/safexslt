<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- xsltCheckWritePath (security.c:289-338) walks the name from the END and creates EVERY missing directory,
     so a deep href leaves the whole chain behind. The folders are compared by the difftest only through the
     files inside them. -->
<xsl:template match="/"><out><xsl:document href="a/b/c/d.xml"><r/></xsl:document>
<xsl:document href="e/f.xml"><r/></xsl:document>
<xsl:document href="g/h/i.xml"><r/></xsl:document></out></xsl:template>
</xsl:stylesheet>