<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:my="my://own.uri"
  extension-element-prefixes="func"
  exclude-result-prefixes="my func">

  <!-- TWO included files declare the SAME key. Both are parsed through the principal into one hash, so the
       second xmlHashAddEntry2 fails (functions.c:570) and the load fails. -->
  <func:function name="my:f">
    <func:result>from inc-a</func:result>
  </func:function>

</xsl:stylesheet>