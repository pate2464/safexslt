<?xml version="1.0"?>
<!-- an include AS the document root — the markers stay invisible, so the root is the replacement element and
     the counts see one element only. -->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:xi="http://www.w3.org/2003/XInclude">
<xsl:output method="text"/>
<xsl:template match="/">all=<xsl:value-of select="count(//*)"/> node=<xsl:value-of select="count(//node())"/> inc=<xsl:value-of select="count(//xi:include)"/> root=<xsl:value-of select="name(/*)"/>
<copy-of-root><xsl:copy-of select="/*"/></copy-of-root>
</xsl:template>
</xsl:stylesheet>