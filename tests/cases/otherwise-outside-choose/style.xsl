<?xml version="1.0"?>
<xsl:stylesheet xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="1.0">
  <!-- (xalan conditionalerr12): xsl:otherwise NOT parented by xsl:choose — it sits directly inside
       xsl:for-each. libxslt rejects at stylesheet-PARSE time via xsltCheckParentElement (preproc.c:2281):
       "element otherwise is not allowed within that context" -> style->errors++ -> the load fails before the
       input is read. We must reject too. -->
  <xsl:template match="/doc">
    <out>
      <xsl:for-each select="person">
        <xsl:otherwise>Male: </xsl:otherwise>
        <xsl:value-of select="name"/>
      </xsl:for-each>
    </out>
  </xsl:template>
</xsl:stylesheet>