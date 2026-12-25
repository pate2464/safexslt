<?xml version="1.0"?>
<xsl:stylesheet xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="1.0">
<xsl:output method="xml" encoding="UTF-8"/>
  <!-- 99 nested concat levels. Compile depth 10*99 = 990 < 1000, so both the oracle and we ACCEPT and print
       100 'a' characters. -->
<xsl:template match="/">
<out><xsl:value-of select='concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a",concat("a","a")))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))'/></out>
</xsl:template>
</xsl:stylesheet>
