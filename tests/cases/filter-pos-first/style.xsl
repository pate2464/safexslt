<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- libxml2's two positional fast paths (2.11.9 xpath.c:13220 "()[1]" and :13265 "()[last()]") break BEFORE
       the filter op's CHECK_TYPE0(XPATH_NODESET) at :13335, so a target whose compiled ch1 is a SORT is
       answered with its own value even when it is not a node-set. Every select below is rc 0 on the judge. -->
  <xsl:template match="/">
    <out>
      <add><xsl:value-of select="(1 + 2)[1]"/></add>
      <sub><xsl:value-of select="(2 - 1)[1]"/></sub>
      <mul><xsl:value-of select="(2 * 3)[1]"/></mul>
      <div0><xsl:value-of select="(1 div 0)[1]"/></div0>
      <neg><xsl:value-of select="(-1)[1]"/></neg>
      <count><xsl:value-of select="(count(//a))[1]"/></count>
      <lastfn><xsl:value-of select="(last())[1]"/></lastfn>
      <bool><xsl:value-of select="(true())[1]"/></bool>
      <doublegroup><xsl:value-of select="((1 + 2))[1]"/></doublegroup>
      <grouppred><xsl:value-of select="(1 + 2)[(1)]"/></grouppred>
      <addlast><xsl:value-of select="(1 + 2)[last()]"/></addlast>
      <countlast><xsl:value-of select="(count(//a))[last()]"/></countlast>
      <nestedlast><xsl:value-of select="((1 + 2)[last()])[1]"/></nestedlast>
      <nsfirst><xsl:value-of select="(//a)[1]"/></nsfirst>
      <nslast><xsl:value-of select="(//a)[last()]"/></nslast>
      <nsnested><xsl:value-of select="((//a)[last()])[1]"/></nsnested>
      <nstwo><xsl:value-of select="(//a)[1][1]"/></nstwo>
      <nsgrp><xsl:value-of select="(//a)[(last())]"/></nsgrp>
      <nsunion><xsl:value-of select="(//a|//a)[1]"/></nsunion>
      <nsaxis><xsl:value-of select="((//a)/a)[1]"/></nsaxis>
      <nsfilterlast><xsl:value-of select="((//a)[1])[last()]"/></nsfilterlast>
    </out>
  </xsl:template>
</xsl:stylesheet>