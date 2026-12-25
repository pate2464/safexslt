<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:exsl="http://exslt.org/common" extension-element-prefixes="exsl">
<xsl:template match="/">
<exsl:document href="out.xml" method="xml"><r><xsl:copy-of select="//@a"/></r></exsl:document>
A[<xsl:value-of select="//@a"/>]
</xsl:template>
</xsl:stylesheet>
