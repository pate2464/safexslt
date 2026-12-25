<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <!-- Soak stylesheet: a site tree in, a sitemap.xml out. Exercises for-each
       with a sorted select, concat() over a node-set argument, the ancestor
       axis with an attribute test, and choose/when/otherwise. -->

  <xsl:output method="xml" indent="yes"/>

  <xsl:template match="/">
    <urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
      <xsl:for-each select="//page">
        <xsl:sort select="@href"/>
        <url>
          <loc><xsl:value-of select="concat(/site/@base, @href)"/></loc>
          <lastmod><xsl:value-of select="@lastmod"/></lastmod>
          <changefreq><xsl:value-of select="@freq"/></changefreq>
          <priority>
            <xsl:choose>
              <xsl:when test="ancestor::section">
                <xsl:value-of select="ancestor::section/@priority"/>
              </xsl:when>
              <xsl:otherwise>0.5</xsl:otherwise>
            </xsl:choose>
          </priority>
        </url>
      </xsl:for-each>
    </urlset>
  </xsl:template>

</xsl:stylesheet>