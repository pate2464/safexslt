/* Parameters: as XPath, as plain strings, with a namespace, and broken ones. */
#include "t.h"
int main(void) {
    const char *p[] = {"a", "'lit'", "n", "1+2", "x", "/r/i[2]", "late", "$a", NULL};
    const char *q[] = {"a", "it's \"both\"", "{urn:p}z", "ns", NULL};
    const char *bad[] = {"a", "1+", NULL};
    xsltStylesheetPtr st; xmlDocPtr in, res; xsltTransformContextPtr c;
    t_init(); xsltSetGenericErrorFunc(NULL, t_quiet); xmlSetGenericErrorFunc(NULL, t_quiet);
    st = t_style(XSL("<xsl:param name='a' select='\"da\"'/><xsl:param name='n'/><xsl:param name='x'/><xsl:param name='late'/><xsl:param name='p:z' xmlns:p='urn:p' select='0'/>"
        "<xsl:variable name='v' select='concat($a,\"!\")'/><xsl:template match='/'><o xmlns:p='urn:p'><xsl:value-of select='concat($a,\"|\",$n,\"|\",$x,\"|\",$late,\"|\",$v,\"|\",$p:z)'/></o></xsl:template>"));
    in = t_doc("<r><i>1</i><i>2</i></r>", "in.xml");
    res = xsltApplyStylesheet(st, in, p); t_show("xpath params", res, st); xmlFreeDoc(res);
    res = xsltApplyStylesheet(st, in, NULL); t_show("defaults", res, st); xmlFreeDoc(res);
    res = xsltApplyStylesheet(st, in, bad); t_show("bad xpath", res, st); xmlFreeDoc(res);
    c = xsltNewTransformContext(st, in);
    printf("quote %d\n", xsltQuoteUserParams(c, q));
    printf("quote one %d\n", xsltQuoteOneUserParam(c, BAD_CAST "n", BAD_CAST "<raw>"));
    printf("eval one %d\n", xsltEvalOneUserParam(c, BAD_CAST "x", BAD_CAST "2*21"));
    res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); t_show("ctxt params", res, st); xmlFreeDoc(res);
    xsltFreeTransformContext(c); xmlFreeDoc(in); xsltFreeStylesheet(st);
    return t_done();
}
