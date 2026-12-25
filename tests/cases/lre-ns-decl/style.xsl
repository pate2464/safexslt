<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <!-- an LRE created inside a parent bound to ANOTHER namespace must carry its own xmlns. A stylesheet's
       default declaration binds every unprefixed descendant, so `<yyy/>` here is in urn:d and needs the
       declaration when its parent is in urn:a. Covers Xalan namespace38/39/ 61/63/78/87/105/107/109/115 plus
       the reuse and own-declaration shapes. -->
  <xsl:template match="/">
    <out xmlns="urn:d">
      <xsl:element namespace="urn:a" name="foo">
        <yyy/>
      </xsl:element>
      <xsl:element namespace="" name="bar">
        <baz/>
      </xsl:element>
      <xsl:element namespace="urn:a" name="qux">
        <quux xmlns:e="urn:e"/>
        <fred/>
      </xsl:element>
      <xsl:element namespace="urn:a" name="deep">
        <mid>
          <leaf/>
        </mid>
      </xsl:element>
      <plain xmlns="urn:p">
        <inner/>
      </plain>
    </out>
  </xsl:template>
</xsl:stylesheet>