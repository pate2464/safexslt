<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <!-- consecutive predicates → the DIRECT whole-document re-evaluation (pattern.c:523); registered functions
       resolve there too. -->
  <xsl:template match="i[generate-id()][generate-id()]">PRED</xsl:template>

</xsl:stylesheet>