<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:m="urn:m">
<xsl:template match="/"><r><xsl:element name="m:c" namespace="urn:e"><e m:x="1"/>
<e m:x="{1+1}" m:y="2" z="3" m:w="4"/><m:e m:x="1"/><q/><f><i m:x="1"/></f>
<xsl:element name="m:c" namespace="urn:e"><e xmlns:m="urn:other" m:x="1"><i xmlns:m="urn:m" m:x="1"/></e></xsl:element></xsl:element>
<xsl:element name="m:c" namespace="urn:e"><xsl:attribute name="m:a" namespace="urn:m">1</xsl:attribute><xsl:attribute name="m:b" namespace="urn:m">2</xsl:attribute><e><xsl:attribute name="m:a" namespace="urn:m">1</xsl:attribute><xsl:attribute name="m:b" namespace="urn:e">2</xsl:attribute></e></xsl:element></r></xsl:template>
</xsl:stylesheet>
