<?xml version="1.0"?>
<!-- The token arrives ONE LEVEL DEEPER: mid.xsl has no token of its own, so the
     parent style only learns `ex` while THIS file is parsed. -->
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

  <xsl:include href="inc.xsl"/>

  <xsl:template name="mid"/>

</xsl:stylesheet>