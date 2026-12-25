<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <!-- Soak stylesheet: an internal feed list in, an RSS 2.0 channel out.
       Items are sorted by publication date, newest first. -->

  <xsl:output method="xml" indent="yes"/>

  <xsl:template match="/">
    <rss version="2.0">
      <channel>
        <title><xsl:value-of select="feed/@title"/></title>
        <link><xsl:value-of select="feed/@link"/></link>
        <description><xsl:value-of select="feed/@description"/></description>
        <xsl:for-each select="feed/entry">
          <xsl:sort select="published" order="descending"/>
          <item>
            <title><xsl:value-of select="title"/></title>
            <link><xsl:value-of select="link"/></link>
            <author><xsl:value-of select="author"/></author>
            <pubDate><xsl:value-of select="published"/></pubDate>
            <guid isPermaLink="true"><xsl:value-of select="link"/></guid>
            <description><xsl:value-of select="summary"/></description>
          </item>
        </xsl:for-each>
      </channel>
    </rss>
  </xsl:template>

</xsl:stylesheet>