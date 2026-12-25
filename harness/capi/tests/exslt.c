/* The REAL libexslt on top of the library under test: it registers its functions through the public API. */
#include "t.h"
#include <libexslt/exslt.h>
int main(void) {
    xsltStylesheetPtr st; xmlDocPtr in, res;
    t_init(); exsltRegisterAll(); printf("%d\n", exsltLibexsltVersion);
    st = t_style("<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:s='http://exslt.org/strings' xmlns:m='http://exslt.org/math' xmlns:d='http://exslt.org/dates-and-times' xmlns:t='http://exslt.org/sets' xmlns:x='http://exslt.org/common' xmlns:f='http://exslt.org/functions' xmlns:y='http://exslt.org/dynamic' xmlns:u='urn:u' extension-element-prefixes='f' exclude-result-prefixes='s m d t x y u'>"
        "<f:function name='u:sq'><xsl:param name='n'/><f:result select='$n * $n'/></f:function><xsl:template match='/'><xsl:variable name='v'><q>1</q><q>2</q></xsl:variable><o><a><xsl:copy-of select='s:tokenize(\"a,b\",\",\")'/></a><b><xsl:value-of select='m:max(//i)'/></b><c><xsl:value-of select='d:add(\"2024-01-31\",\"P1M\")'/></c>"
        "<d><xsl:value-of select='count(t:distinct(//i))'/></d><e><xsl:value-of select='count(x:node-set($v)/q)'/></e><f><xsl:value-of select='u:sq(7)'/></f><g><xsl:value-of select='y:evaluate(\"1+1\")'/></g></o></xsl:template></xsl:stylesheet>");
    in = t_doc("<r><i>3</i><i>10</i><i>3</i></r>", "in.xml"); res = xsltApplyStylesheet(st, in, NULL); t_show("exslt", res, st);
    xmlFreeDoc(res); xmlFreeDoc(in); xsltFreeStylesheet(st);
    return t_done();
}
