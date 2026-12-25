<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:e="http://exslt.org/common" extension-element-prefixes="e">
  <xsl:template match="/">
    <e:document href="gb2312.xml" encoding="EUC-CN"><xsl:copy-of select="a"/></e:document>
    <e:document href="gbk.xml" encoding="CP936"><xsl:copy-of select="a"/></e:document>
    <e:document href="gb18030.xml" encoding="GB18030"><xsl:copy-of select="a"/></e:document>
    <e:document href="big5.xml" encoding="Big-5"><xsl:copy-of select="a"/></e:document>
    <e:document href="euc-kr.xml" encoding="EUC-KR"><xsl:copy-of select="a"/></e:document>
    <e:document href="uhc.xml" encoding="CP949"><xsl:copy-of select="a"/></e:document>
    <done/>
  </xsl:template>
</xsl:stylesheet>
