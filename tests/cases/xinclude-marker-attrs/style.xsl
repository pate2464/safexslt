<?xml version="1.0"?>
<!-- the XINCLUDE_START marker keeps the include's href/foo attributes, but it is type 19, so no node test and
     no attribute axis selects it or its attributes. If a future libxslt ever exposed a marker, the href/foo
     counts below would become non-zero and this case would fail. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:xi="http://www.w3.org/2003/XInclude">
<xsl:output method="text"/>
<xsl:template match="/">all=<xsl:value-of select="count(//@*)"/> inc=<xsl:value-of select="count(//xi:include)"/> foo=<xsl:value-of select="count(//@foo)"/> href=<xsl:value-of select="count(//@href)"/> a=<xsl:value-of select="count(//@a)"/> </xsl:template>
</xsl:stylesheet>