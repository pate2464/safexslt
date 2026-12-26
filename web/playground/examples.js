const sheet = (body, more = "") => `<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"${more}>
${body}
</xsl:stylesheet>
`;

export const examples = {
  "RSS feed as a page": {
    page: true,
    style: sheet(`  <xsl:output method="html" indent="yes"/>
  <xsl:template match="/rss/channel">
    <html>
      <head><title><xsl:value-of select="title"/></title></head>
      <body style="font-family: sans-serif; max-width: 40em; margin: 2em auto">
        <h1><xsl:value-of select="title"/></h1>
        <p><xsl:value-of select="description"/></p>
        <xsl:for-each select="item">
          <h2><a href="{link}"><xsl:value-of select="title"/></a></h2>
          <small><xsl:value-of select="pubDate"/></small>
          <p><xsl:value-of select="description"/></p>
        </xsl:for-each>
      </body>
    </html>
  </xsl:template>`),
    input: `<?xml version="1.0"?>
<rss version="2.0">
  <channel>
    <title>The Lighthouse</title>
    <description>Notes from the coast</description>
    <item>
      <title>First storm of the winter</title>
      <link>https://example.com/storm</link>
      <pubDate>Mon, 07 Dec 2026 08:00:00 GMT</pubDate>
      <description>Waves over the wall, and a very wet dog.</description>
    </item>
    <item>
      <title>A new lamp</title>
      <link>https://example.com/lamp</link>
      <pubDate>Sun, 29 Nov 2026 17:30:00 GMT</pubDate>
      <description>Brighter than the old one &amp; half the power.</description>
    </item>
  </channel>
</rss>
`,
  },
  "Group and sum with keys": {
    style: sheet(`  <xsl:output indent="yes"/>
  <xsl:key name="by-city" match="order" use="@city"/>
  <xsl:template match="/orders">
    <totals>
      <xsl:for-each select="order[generate-id() = generate-id(key('by-city', @city)[1])]">
        <xsl:sort select="sum(key('by-city', @city)/@amount)" data-type="number" order="descending"/>
        <city name="{@city}" orders="{count(key('by-city', @city))}">
          <xsl:value-of select="format-number(sum(key('by-city', @city)/@amount), '#,##0.00')"/>
        </city>
      </xsl:for-each>
    </totals>
  </xsl:template>`),
    input: `<orders>
  <order city="Oslo" amount="120.50"/>
  <order city="Lima" amount="999"/>
  <order city="Oslo" amount="75.25"/>
  <order city="Pune" amount="310"/>
  <order city="Lima" amount="1250.75"/>
</orders>
`,
  },
  "Change one thing, copy the rest": {
    style: sheet(`  <xsl:template match="@*|node()">
    <xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy>
  </xsl:template>
  <!-- Everything stays as it is, apart from the prices. -->
  <xsl:template match="price">
    <price currency="EUR"><xsl:value-of select="format-number(. * 0.9, '0.00')"/></price>
  </xsl:template>`),
    input: `<menu>
  <!-- today -->
  <dish id="1"><name>Soup</name><price>6.50</price></dish>
  <dish id="2"><name>Curry</name><price>12.00</price></dish>
</menu>
`,
  },
  "Split text with EXSLT": {
    style: sheet(`  <xsl:output indent="yes"/>
  <xsl:template match="/tags">
    <list>
      <xsl:for-each select="set:distinct(str:tokenize(., ', '))">
        <xsl:sort/>
        <tag><xsl:value-of select="."/></tag>
      </xsl:for-each>
    </list>
  </xsl:template>`, `
    xmlns:str="http://exslt.org/strings" xmlns:set="http://exslt.org/sets"
    exclude-result-prefixes="str set"`),
    input: `<tags>xml, rust, xslt, rust, wasm, xml</tags>
`,
  },
  "Links of an HTML page": {
    html: true,
    style: sheet(`  <xsl:output method="text"/>
  <xsl:template match="/">
    <xsl:for-each select="//a[@href]">
      <xsl:value-of select="concat(normalize-space(.), ' -> ', @href, '&#10;')"/>
    </xsl:for-each>
  </xsl:template>`),
    input: `<title>Not even valid HTML</title>
<p>See <a href=/docs>the docs</a>
<p>or <a href="/chat">the <b>chat</a>.
`,
  },
};
