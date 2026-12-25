<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- Content-declaration depth pin: a content model nested 128 deep parses —
       parser.c:6223 (xmlParseElementChildrenContentDecl) fails at depth > 128
       (without XML_PARSE_HUGE), so 129 is an error. Both sides must agree. -->
<xsl:template match="@*|node()"><xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy></xsl:template>
</xsl:stylesheet>
