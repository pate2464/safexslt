<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:exsl="http://exslt.org/common">
<xsl:output indent="yes"/>
<xsl:template match="/"><r><xsl:apply-templates select="//i"/><two><xsl:apply-templates select="//i"/></two>
<xsl:variable name="f"><xsl:copy-of select="/"/></xsl:variable>
<rvt><xsl:apply-templates select="exsl:node-set($f)//i"/></rvt>
<rvt2><xsl:apply-templates select="exsl:node-set($f)//i"/></rvt2>
<again><xsl:apply-templates select="//i"/></again>
<doc><xsl:apply-templates select="document('b.xml')//i"/></doc>
<mixed><xsl:apply-templates select="//i|document('b.xml')//i"/></mixed>
<num><xsl:for-each select="//i"><n><xsl:number level="any" count="i[@k=current()/@k][true()]"/></n></xsl:for-each></num>
<var><xsl:for-each select="//i"><xsl:variable name="k" select="@k"/><n><xsl:number level="any" count="i[@k=$k][true()]"/></n></xsl:for-each></var>
<second><xsl:for-each select="//i"><xsl:variable name="k" select="@k"/><n><xsl:number level="any" count="d[$k][false()]|i[@k=$k][true()]"/></n></xsl:for-each></second>
<from><xsl:for-each select="//i"><xsl:variable name="k" select="@k"/><n><xsl:number level="any" from="i[@k!=$k][true()]"/></n></xsl:for-each></from>
</r></xsl:template>
<xsl:template match="i[@k=current()/@k][true()]"><hit k="{@k}"/></xsl:template>
<xsl:template match="i"><miss k="{@k}"/></xsl:template>
</xsl:stylesheet>
