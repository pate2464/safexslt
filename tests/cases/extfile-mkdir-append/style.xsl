<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<!-- transform.c:3491 runs xsltCheckWrite BEFORE the append/non-append split at :3826, so append="yes" gets
     the SAME directory creation. The C's fopen(filename, "ab") then opens the raw name, forward slashes
     included. -->
<xsl:template match="/"><out><xsl:document href="ap/bc/c.xml" append="yes"><r/></xsl:document>
<xsl:document href="ap/bc/c.xml" append="yes"><s/></xsl:document>
<xsl:document href="empty/dir/o.xml"><xsl:if test="false()">x</xsl:if></xsl:document></out></xsl:template>
</xsl:stylesheet>