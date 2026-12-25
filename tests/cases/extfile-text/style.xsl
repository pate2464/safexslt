<xsl:stylesheet version="1.1" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:exsl="http://exslt.org/common" xmlns:saxon="http://icl.com/saxon"
    extension-element-prefixes="exsl saxon" exclude-result-prefixes="exsl saxon">
<!-- The files written here are compared with libxslt's byte for byte (see harness/difftest.py). -->

<xsl:template match="/"><out><xsl:document href="o.txt" method="text"><a>x &lt; y &amp; caf&#233;</a> z</xsl:document>
<xsl:document href="p.txt" method="text" encoding="ISO-8859-1">caf&#233;</xsl:document></out></xsl:template>
</xsl:stylesheet>
