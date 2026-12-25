<xsl:stylesheet version="1.1" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:exsl="http://exslt.org/common" xmlns:saxon="http://icl.com/saxon"
    extension-element-prefixes="exsl saxon" exclude-result-prefixes="exsl saxon">
<!-- The files written here are compared with libxslt's byte for byte (see harness/difftest.py). -->

<xsl:template match="/"><out><xsl:document href="o.html"><html><head><title>t</title></head><body><br/><p>caf&#233; &lt;b&gt;</p><script>a &lt; b</script></body></html></xsl:document>
<xsl:document href="p.xml">text first<html><br/></html></xsl:document>
<xsl:document href="q.html"><HTML><body><br/></body></HTML></xsl:document></out></xsl:template>
</xsl:stylesheet>
