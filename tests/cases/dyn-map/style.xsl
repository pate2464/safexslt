<?xml version="1.0"?>
<!-- the EXSLT dynamic module's dyn:map (libexslt/dynamic.c:98-278). Every shape below was verified against
     the real xsltproc (libxslt 1.1.45 + libxml2 2.11.9) before the port: the fold arms and the container
     children are the exslt/dynamic/dynmap.xsl shapes under different names, and the
     swallow/namespace/RTF/recursion shapes were probed one by one. (An XML comment may not contain a double
     hyphen, so no separators here.) -->
<xsl:stylesheet version="1.0"
    xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:dyn="http://exslt.org/dynamic"
    exclude-result-prefixes="dyn"
    xmlns:d="urn:d">

<xsl:template match="/doc">
<result>
  <!-- dynamic.c:190-197. The NODESET arm: xmlXPathNodeSetAdd per node —
       pointer dedup, append, NO sort. Two holders contribute their long-text
       children in iteration order. -->
  <nodeset><xsl:copy-of select="dyn:map(//holder, 'child::*[string-length(.) &gt; 3]')"/></nodeset>
  <!-- The same arm's dedup: three siblings mapped to their shared parent
       answer ONE node (p5: count 1). -->
  <dedup><xsl:copy-of select="dyn:map(//a, '..')"/></dedup>
  <!-- dynamic.c:198-253. The scalar arms each build one exsl element under
       the container with its OWN exsl declaration; the text child is ALWAYS
       present — false() prints an EMPTY exsl:boolean (p5 falsearm). -->
  <boolean><xsl:copy-of select="dyn:map(*, 'string-length(name()) &gt; 3')"/></boolean>
  <number><xsl:copy-of select="dyn:map(*, 'count(*)')"/></number>
  <string><xsl:copy-of select="dyn:map(*, 'name()')"/></string>
  <falsearm><xsl:copy-of select="dyn:map(//a, 'false()')"/></falsearm>
  <!-- dynamic.c:216-236. The NUMBER arm formats through
       xmlXPathCastNumberToString (xpath.c:4370): 1 div 3 prints with 15
       decimals (p5 numberfmt). -->
  <numfmt><xsl:copy-of select="dyn:map(//a, '1 div 3')"/></numfmt>
  <!-- dynamic.c:161-167. contextSize = nodeNr, proximity counts 1..nodeNr;
       the for-each body runs once per folded exsl:string child. -->
  <poslast><xsl:for-each select="dyn:map(//a, 'concat(position(), &quot;/&quot;, last())')"><v><xsl:copy-of select="."/></v></xsl:for-each></poslast>
  <!-- dynamic.c:139-141. The empty string, a broken expression and a
       divide-by-zero are all swallowed into the :125 EMPTY node-set, rc 0
       (p6/p6b). -->
  <swallow>[<xsl:value-of select="dyn:map(//a, '')"/>][<xsl:value-of select="dyn:map(//a, 'bad(')"/>][<xsl:value-of select="dyn:map(//a, '1/0')"/>]</swallow>
  <!-- dynamic.c:187-188. A per-node evaluation FAILURE contributes nothing
       and the loop continues: the undefined-prefix call folds nothing while
       the next call still folds. -->
  <nodefail><xsl:copy-of select="dyn:map(//a, 'nosuchprefix:x')"/><xsl:copy-of select="dyn:map(//a, 'name()')"/></nodefail>
  <!-- dynamic.c:121. PopNodeSet accepts XPATH_XSLT_TREE: an RTF argument is
       ONE node (the container root), and name() of a document node is
       "" — one EMPTY exsl:string (p3). -->
  <rtf><xsl:variable name="t"><a>x</a><b>y</b></xsl:variable><xsl:copy-of select="dyn:map($t, 'name()')"/></rtf>
  <!-- dynamic.c:170-185. A namespace node's owner comes from ns->next (our
       ns_owner): d:doc's axis answers the xml hit + the d and e
       declarations. The copy adds only the e declaration — d is already in
       scope on the result root (p4 copyof2). -->
  <nsaxis><xsl:copy-of select="dyn:map(//d:doc, 'namespace::*')"/></nsaxis>
  <!-- dynamic.c:71-style budget: the self-referential expression recurses
       until the depth runs out and unwinds into the empty-node-set arm
       (p7, oracle rc 0 — exslt/dynamic/recursion's `map` half). -->
  <recursion><xsl:apply-templates select="src"/></recursion>
  <!-- dynamic.c:287-296. The module registers TWO functions and NO elements
       (p5 avail: true|false). -->
  <available>[<xsl:value-of select="function-available('dyn:map')"/>|<xsl:value-of select="element-available('dyn:map')"/>]</available>
</result>
</xsl:template>

<xsl:template match="src">
<src>[<xsl:value-of select="dyn:map(., .)"/>]</src>
</xsl:template>

</xsl:stylesheet>