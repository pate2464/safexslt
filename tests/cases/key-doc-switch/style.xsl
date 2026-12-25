<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                              xmlns:b="urn:test:bib">

  <!-- key() resolves its tables from the CONTEXT NODE's document (libxslt functions.c:490-546 —
       `xpctxt->node->doc`), not from the input. Mirrors Xalan idkey18 (document('bib.xml')) and idkey50
       (document('')). -->
  <xsl:key name="bib" match="entry" use="@name"/>
  <xsl:key name="ns-to-binding" match="b:bind" use="@binding"/>

  <!-- Keyable nodes in the STYLESHEET's own tree (idkey50's lookup-table 1.6). -->
  <b:bind uri="u-http" binding="HTTP"/>
  <b:bind uri="u-soap" binding="SOAP"/>

  <xsl:template match="/doc">
    <out>
      <!-- 1. inside document('bib.xml'): the LOADED document's table -->
      <loaded><xsl:for-each select="document('bib.xml')">
        <xsl:value-of select="key('bib','XML')"/>
      </xsl:for-each></loaded>
      <!-- 2. the same key with NO switch: the INPUT's own table -->
      <input><xsl:value-of select="key('bib','XML')"/></input>
      <!-- 3. a second loaded document gets its OWN table, same key name -->
      <other><xsl:for-each select="document('other.xml')">
        <xsl:value-of select="key('bib','XML')"/>
      </xsl:for-each></other>
      <!-- 4. document('') keys the STYLESHEET's tree -->
      <self><xsl:for-each select="document('')">
        <xsl:value-of select="key('ns-to-binding','HTTP')/@uri"/>
      </xsl:for-each></self>
      <!-- 5. a nested switch: the innermost document wins -->
      <nested><xsl:for-each select="document('bib.xml')">
        <xsl:for-each select="document('other.xml')">
          <xsl:value-of select="key('bib','XML')"/>
        </xsl:for-each>
      </xsl:for-each></nested>
      <!-- 6. back at the top level: still the INPUT's table -->
      <again><xsl:value-of select="key('bib','XML')"/></again>
      <!-- 7. a value the loaded document does not have is empty there -->
      <missing><xsl:for-each select="document('bib.xml')">
        <xsl:value-of select="key('bib','NOPE')"/>
      </xsl:for-each>[<xsl:value-of select="key('bib','NOPE')"/>]</missing>
    </out>
  </xsl:template>

</xsl:stylesheet>