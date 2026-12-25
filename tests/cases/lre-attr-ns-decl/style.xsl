<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:ext="http://somebody.elses.extension">
  <!-- the LRE-attribute namespace lookup must be BOUND before the declaration is added — a `match` scrutinee
       holds its borrow guard for the whole expression, so the "not in scope yet" arm's borrow_mut() panicked.
       Covers Xalan lre10 (an extension-namespace attribute on a literal result element) plus the reuse shape
       and the nested shape. -->
  <xsl:template match="/">
    <out ext:size="big" english="to leave"/>
    <out2 xmlns:ext="urn:own-decl" ext:size="small"/>
    <wrap ext:size="deep">
      <inner ext:size="deeper" keep="y"/>
    </wrap>
  </xsl:template>
</xsl:stylesheet>