<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:e="http://exslt.org/common" extension-element-prefixes="e">
<xsl:template match="/">
<e:document href="out0.txt" method="text" encoding="tscii"><xsl:value-of select="a"/></e:document>
<e:document href="out1.txt" method="text" encoding="tcvn"><xsl:value-of select="a"/></e:document>
</xsl:template>
</xsl:stylesheet>
