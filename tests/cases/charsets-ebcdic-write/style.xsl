<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:e="http://exslt.org/common" extension-element-prefixes="e">
  <xsl:template match="/">
    <e:document href="ebcdic-cp-it.xml" method="xml" encoding="ebcdic-cp-it"><xsl:copy-of select="a"/></e:document>
    <e:document href="ebcdic-cp-it.text" method="text" encoding="ebcdic-cp-it"><xsl:copy-of select="a"/></e:document>
    <e:document href="CP280.xml" method="xml" encoding="CP280"><xsl:copy-of select="a"/></e:document>
    <e:document href="CP280.text" method="text" encoding="CP280"><xsl:copy-of select="a"/></e:document>
    <e:document href="IBM037.xml" method="xml" encoding="IBM037"><xsl:copy-of select="a"/></e:document>
    <e:document href="IBM037.text" method="text" encoding="IBM037"><xsl:copy-of select="a"/></e:document>
    <e:document href="cp500.xml" method="xml" encoding="cp500"><xsl:copy-of select="a"/></e:document>
    <e:document href="cp500.text" method="text" encoding="cp500"><xsl:copy-of select="a"/></e:document>
    <e:document href="IBM1047.xml" method="xml" encoding="IBM1047"><xsl:copy-of select="a"/></e:document>
    <e:document href="IBM1047.text" method="text" encoding="IBM1047"><xsl:copy-of select="a"/></e:document>
    <e:document href="cp1140.xml" method="xml" encoding="cp1140"><xsl:copy-of select="a"/></e:document>
    <e:document href="cp1140.text" method="text" encoding="cp1140"><xsl:copy-of select="a"/></e:document>
    <e:document href="ibm273.xml" method="xml" encoding="ibm273"><xsl:copy-of select="a"/></e:document>
    <e:document href="ibm273.text" method="text" encoding="ibm273"><xsl:copy-of select="a"/></e:document>
    <e:document href="cp1141.xml" method="xml" encoding="cp1141"><xsl:copy-of select="a"/></e:document>
    <e:document href="cp1141.text" method="text" encoding="cp1141"><xsl:copy-of select="a"/></e:document>
    <e:document href="ebcdic-cp-fr.xml" method="xml" encoding="ebcdic-cp-fr"><xsl:copy-of select="a"/></e:document>
    <e:document href="ebcdic-cp-fr.text" method="text" encoding="ebcdic-cp-fr"><xsl:copy-of select="a"/></e:document>
    <e:document href="ibm285.xml" method="xml" encoding="ibm285"><xsl:copy-of select="a"/></e:document>
    <e:document href="ibm285.text" method="text" encoding="ibm285"><xsl:copy-of select="a"/></e:document>
    <e:document href="ibm284.xml" method="xml" encoding="ibm284"><xsl:copy-of select="a"/></e:document>
    <e:document href="ibm284.text" method="text" encoding="ibm284"><xsl:copy-of select="a"/></e:document>
    <done/>
  </xsl:template>
</xsl:stylesheet>
