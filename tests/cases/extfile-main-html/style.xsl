<xsl:stylesheet version="1.1" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:exsl="http://exslt.org/common" xmlns:saxon="http://icl.com/saxon"
    extension-element-prefixes="exsl saxon" exclude-result-prefixes="exsl saxon">
<!-- The files written here are compared with libxslt's byte for byte (see harness/difftest.py). -->
<xsl:output method="html" indent="yes"/>
<xsl:template match="/"><out><xsl:document href="o.xml"><r a='caf&#233;'>caf&#233; &#8364;<q/><q><z/></q></r></xsl:document>
<xsl:document href="p.xml" method="xml"><html><br/></html></xsl:document></out></xsl:template>
</xsl:stylesheet>
