<xsl:stylesheet version="1.1" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:exsl="http://exslt.org/common" xmlns:saxon="http://icl.com/saxon"
    extension-element-prefixes="exsl saxon" exclude-result-prefixes="exsl saxon">
<!-- The files written here are compared with libxslt's byte for byte (see harness/difftest.py). -->

<xsl:template match="/"><out><xsl:document href="o.xml" omit-xml-declaration="yes"><r a='caf&#233;'>caf&#233; &#8364;<q/><q><z/></q></r></xsl:document>
<xsl:document href="p.xml" standalone="yes"><r a='caf&#233;'>caf&#233; &#8364;<q/><q><z/></q></r></xsl:document>
<xsl:document href="q.xml" version="1.1"><r a='caf&#233;'>caf&#233; &#8364;<q/><q><z/></q></r></xsl:document>
<xsl:document href="s.xml" indent="yes"><r a='caf&#233;'>caf&#233; &#8364;<q/><q><z/></q></r></xsl:document></out></xsl:template>
</xsl:stylesheet>
