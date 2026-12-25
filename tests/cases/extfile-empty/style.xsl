<xsl:stylesheet version="1.1" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:exsl="http://exslt.org/common" xmlns:saxon="http://icl.com/saxon"
    extension-element-prefixes="exsl saxon" exclude-result-prefixes="exsl saxon">
<!-- The files written here are compared with libxslt's byte for byte (see harness/difftest.py). -->

<xsl:template match="/"><out><xsl:document href="o.xml"></xsl:document>
<xsl:document href="p.xml"><!-- nothing --></xsl:document>
<xsl:document href="q.xml"><xsl:comment>c</xsl:comment></xsl:document>
<xsl:document href="r.txt" method="text"><r/></xsl:document></out></xsl:template>
</xsl:stylesheet>
