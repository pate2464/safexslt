<xsl:stylesheet version="1.1" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:exsl="http://exslt.org/common" xmlns:saxon="http://icl.com/saxon"
    extension-element-prefixes="exsl saxon" exclude-result-prefixes="exsl saxon">
<!-- The files written here are compared with libxslt's byte for byte (see harness/difftest.py). -->

<xsl:template match="/"><out><xsl:variable name='m' select="'html'"/><xsl:variable name='e' select="'ISO-8859-1'"/><xsl:document href="{$m}-{1+1}.html" method="{$m}" encoding="{$e}" doctype-system="{$m}.dtd"><html><head><title>t</title></head><body><br/><p>caf&#233; &lt;b&gt;</p><script>a &lt; b</script></body></html></xsl:document></out></xsl:template>
</xsl:stylesheet>
