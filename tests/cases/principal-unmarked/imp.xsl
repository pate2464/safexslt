<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:my="my://own.uri"
  extension-element-prefixes="my">

  <!-- , the NEGATIVE half: the `my` token is registered on THIS style only, so it marks only the elements of
       THIS document. An imported root's tokens never reach the principal (xslt.c:6565 parses the import as
       its own style), so the principal's `<my:elem/>` stays a literal result element and is copied — it must
       NOT be dispatched as an extension element. A union of the chain's tokens would mark it and fail. -->
  <xsl:template name="unused"/>

</xsl:stylesheet>