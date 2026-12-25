<xsl:stylesheet version="1.1" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:exsl="http://exslt.org/common" xmlns:saxon="http://icl.com/saxon"
    extension-element-prefixes="exsl saxon" exclude-result-prefixes="exsl saxon">
<!-- The files written here are compared with libxslt's byte for byte (see harness/difftest.py). -->
<xsl:output cdata-section-elements="c"/>
<xsl:template match="/"><out><xsl:document href="o.xml" cdata-section-elements="q"><r><q>a &lt; b</q><c>a &lt; b</c></r></xsl:document></out></xsl:template>
</xsl:stylesheet>
