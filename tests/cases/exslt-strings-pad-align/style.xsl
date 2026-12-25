<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:str="http://exslt.org/strings"
  exclude-result-prefixes="str">

  <!-- padding and align count CHARACTERS (xmlUTF8Strlen, xmlstring.c:770) while appending whole strings /
       prefixes (xmlUTF8Strsize :945, xmlUTF8Strndup :979). -->
  <xsl:template match="/">
    <out>
      pad-default:  [<xsl:value-of select="str:padding(4)"/>]
      pad-empty:    [<xsl:value-of select="str:padding(3, '')"/>]
      pad-multi:    [<xsl:value-of select="str:padding(7, 'äö')"/>]
      pad-frac:     [<xsl:value-of select="str:padding(2.9)"/>]
      pad-neg:      [<xsl:value-of select="str:padding(-3)"/>]
      pad-nan:      [<xsl:value-of select="str:padding(number('x'))"/>]
      pad-zero:     [<xsl:value-of select="str:padding(0, 'ab')"/>]
      pad-node:     [<xsl:value-of select="str:padding(5, //doc)"/>]
      al-left:      [<xsl:value-of select="str:align('abcd', 'xyzw', 'left')"/>]
      al-right:     [<xsl:value-of select="str:align('abcd', 'xyzw', 'right')"/>]
      al-center:    [<xsl:value-of select="str:align('abcd', 'xyzw', 'center')"/>]
      al-odd:       [<xsl:value-of select="str:align('ab', 'xyzwv', 'center')"/>]
      al-default:   [<xsl:value-of select="str:align('ab', 'xyzwv')"/>]
      al-truncate:  [<xsl:value-of select="str:align('abcdef', 'xy')"/>]
      al-equal:     [<xsl:value-of select="str:align('ab', 'cd')"/>]
      al-empty-pad: [<xsl:value-of select="str:align('ab', '')"/>]
      al-multi:     [<xsl:value-of select="str:align('äö', 'xyzwv', 'center')"/>]
      al-bogus:     [<xsl:value-of select="str:align('ab', 'xyzwv', 'up')"/>]
    </out>
  </xsl:template>

</xsl:stylesheet>