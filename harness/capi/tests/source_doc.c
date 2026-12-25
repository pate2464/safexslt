/* What happens to the caller's input: strip-space changes it, everything else leaves it usable and editable. */
#include "t.h"
static void dump(const char *l, xmlDocPtr d) { xmlChar *m; int n; xmlDocDumpMemory(d, &m, &n); printf("%s %d %s", l, n, (char *)m); xmlFree(m); }
int main(void) {
    xsltStylesheetPtr a, b; xmlDocPtr in, res; xmlNodePtr n; int i;
    t_init();
    a = t_style(XSL("<xsl:key name='k' match='i' use='@id'/><xsl:template match='/'><o id='{generate-id(/)!=\"\"}'><xsl:for-each select='key(\"k\",\"2\")'><xsl:value-of select='.'/>,</xsl:for-each><xsl:value-of select='count(//text())'/></o></xsl:template>"));
    b = t_style(XSL("<xsl:strip-space elements='*'/><xsl:template match='/'><o><xsl:value-of select='count(//text())'/></o></xsl:template>"));
    in = t_doc("<r>\n <i id='1'>a</i>\n <i id='2'>b</i> <j> </j>\n</r>", "in.xml");
    for (i = 0; i < 2; i++) { res = xsltApplyStylesheet(a, in, NULL); t_show("keep", res, a); xmlFreeDoc(res); dump("in", in); }
    res = xsltApplyStylesheet(b, in, NULL); t_show("strip", res, b); xmlFreeDoc(res); dump("in", in);
    for (n = xmlDocGetRootElement(in)->children; n; n = n->next) printf("psvi %d private %d\n", n->psvi != NULL, n->_private != NULL);
    n = xmlNewTextChild(xmlDocGetRootElement(in), NULL, BAD_CAST "i", BAD_CAST "new"); xmlNewProp(n, BAD_CAST "id", BAD_CAST "2");
    res = xsltApplyStylesheet(a, in, NULL); t_show("edited", res, a); xmlFreeDoc(res);
    xmlFreeDoc(in); xsltFreeStylesheet(a); xsltFreeStylesheet(b);
    return t_done();
}
