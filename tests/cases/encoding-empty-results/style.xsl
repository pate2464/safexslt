<xsl:stylesheet version="1.1" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="html" encoding="iso-2022-kr" doctype-public="x"/>
  <xsl:template match="/">
    <xsl:document href="iso-2022-kr.html" method="html" encoding="iso-2022-kr" doctype-system="x"/>
    <xsl:document href="iso-2022-kr.txt" method="text" encoding="iso-2022-kr"><b/></xsl:document>
    <xsl:document href="iso-2022-kr-one.txt" method="text" encoding="iso-2022-kr">x</xsl:document>
    <xsl:document href="iso-2022-cn.html" method="html" encoding="iso-2022-cn" doctype-system="x"/>
    <xsl:document href="iso-2022-cn.txt" method="text" encoding="iso-2022-cn"><b/></xsl:document>
    <xsl:document href="iso-2022-cn-one.txt" method="text" encoding="iso-2022-cn">x</xsl:document>
    <xsl:document href="iso-2022-jp-3.html" method="html" encoding="iso-2022-jp-3" doctype-system="x"/>
    <xsl:document href="iso-2022-jp-3.txt" method="text" encoding="iso-2022-jp-3"><b/></xsl:document>
    <xsl:document href="iso-2022-jp-3-one.txt" method="text" encoding="iso-2022-jp-3">x</xsl:document>
    <xsl:document href="unicode.html" method="html" encoding="unicode" doctype-system="x"/>
    <xsl:document href="unicode.txt" method="text" encoding="unicode"><b/></xsl:document>
    <xsl:document href="unicode-one.txt" method="text" encoding="unicode">x</xsl:document>
    <xsl:document href="utf-32.html" method="html" encoding="utf-32" doctype-system="x"/>
    <xsl:document href="utf-32.txt" method="text" encoding="utf-32"><b/></xsl:document>
    <xsl:document href="utf-32-one.txt" method="text" encoding="utf-32">x</xsl:document>
    <xsl:document href="utf-32be.html" method="html" encoding="utf-32be" doctype-system="x"/>
    <xsl:document href="utf-32be.txt" method="text" encoding="utf-32be"><b/></xsl:document>
    <xsl:document href="utf-32be-one.txt" method="text" encoding="utf-32be">x</xsl:document>
    <xsl:document href="utf-16.html" method="html" encoding="utf-16" doctype-system="x"/>
    <xsl:document href="utf-16.txt" method="text" encoding="utf-16"><b/></xsl:document>
    <xsl:document href="utf-16-one.txt" method="text" encoding="utf-16">x</xsl:document>
    <xsl:document href="utf-7.html" method="html" encoding="utf-7" doctype-system="x"/>
    <xsl:document href="utf-7.txt" method="text" encoding="utf-7"><b/></xsl:document>
    <xsl:document href="utf-7-one.txt" method="text" encoding="utf-7">x</xsl:document>
    <xsl:document href="ibm930.html" method="html" encoding="ibm930" doctype-system="x"/>
    <xsl:document href="ibm930.txt" method="text" encoding="ibm930"><b/></xsl:document>
    <xsl:document href="ibm930-one.txt" method="text" encoding="ibm930">x</xsl:document>
    <xsl:document href="euc-tw.html" method="html" encoding="euc-tw" doctype-system="x"/>
    <xsl:document href="euc-tw.txt" method="text" encoding="euc-tw"><b/></xsl:document>
    <xsl:document href="euc-tw-one.txt" method="text" encoding="euc-tw">x</xsl:document>
    <xsl:document href="tcvn.html" method="html" encoding="tcvn" doctype-system="x"/>
    <xsl:document href="tcvn.txt" method="text" encoding="tcvn"><b/></xsl:document>
    <xsl:document href="tcvn-one.txt" method="text" encoding="tcvn">x</xsl:document>
  </xsl:template>
</xsl:stylesheet>
