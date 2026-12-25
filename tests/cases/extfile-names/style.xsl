<xsl:stylesheet version="1.1" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:exsl="http://exslt.org/common" xmlns:saxon="http://icl.com/saxon"
    extension-element-prefixes="exsl saxon" exclude-result-prefixes="exsl saxon">
<!-- The files written here are compared with libxslt's byte for byte (see harness/difftest.py). -->

<xsl:template match="/"><out><xsl:document href="with space.xml"><r/></xsl:document>
<xsl:document href="a&amp;b.xml"><r/></xsl:document>
<xsl:document href="sub/dir/o.xml"><r/></xsl:document>
<xsl:document href="pct%20x.xml"><r/></xsl:document></out></xsl:template>
</xsl:stylesheet>
