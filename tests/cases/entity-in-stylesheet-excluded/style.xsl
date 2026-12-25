<!DOCTYPE xsl:stylesheet [<!ENTITY h "<h1 p:a='1'><p:x/></h1>">]>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:p="k" exclude-result-prefixes="p">
<xsl:template match="/"><html>&h;<p:q>&h;</p:q></html></xsl:template></xsl:stylesheet>
