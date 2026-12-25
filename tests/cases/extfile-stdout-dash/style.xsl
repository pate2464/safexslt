<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:exsl="http://exslt.org/common" xmlns:saxon="http://icl.com/saxon"
    extension-element-prefixes="exsl saxon" exclude-result-prefixes="exsl saxon">
<!-- a document element's href="-" is libxml2's STDOUT name — xmlOutputDefaultOpen (xmlIO.c:1271-1272) dup's
     STDOUT_FILENO for exactly strcmp(filename, "-") — so the EXTRA result is PRINTED to stdout (before the
     main result, which xsltproc writes last) and NO file named "-" is created. The difftest compares stdout
     byte for byte, so every shape below is the oracle's truth. -->

<xsl:template match="/"><out>
  <xsl:document href="-"><p>one</p></xsl:document>
  <xsl:document href="-"/>
  <xsl:document href="-" method="text">two</xsl:document>
  <xsl:document href="%2D">three</xsl:document>
  <xsl:document href="-" method="html"><p>four</p></xsl:document>
  <xsl:document href="-" indent="no"><a><b/></a></xsl:document>
  <exsl:document href="-">five</exsl:document>
  <saxon:output href="-">six</saxon:output>
  <xsl:document href="sub.txt">seven<xsl:document href="-">eight</xsl:document></xsl:document>
  <xsl:document href="--">nine</xsl:document>
  <xsl:document href="-.txt">ten</xsl:document>
  <xsl:document href="-" append="yes">eleven</xsl:document>
  <xsl:document href="-" append="yes">twelve</xsl:document>
</out></xsl:template>
</xsl:stylesheet>