<!-- Empty text for rc4. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:c="http://exslt.org/crypto" exclude-result-prefixes="c">
<xsl:template match="/">
<b>[<xsl:value-of select="c:rc4_encrypt('key', '')"/>|<xsl:value-of select="c:rc4_decrypt('key', '')"/>]</b>
</xsl:template>
</xsl:stylesheet>
