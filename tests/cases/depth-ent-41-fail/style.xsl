<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- Entity-nesting pin: a chain of 40 entity references (e1=&e2; ...
       e40="X") is the deepest the parser accepts — parser.c:2622 fails the
       entity decoders at depth > 40 (without XML_PARSE_HUGE), so the 41st
       reference is an error. Both sides must agree. -->
<xsl:template match="@*|node()"><xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy></xsl:template>
</xsl:stylesheet>
