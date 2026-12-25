/* The small helpers that language bindings call directly. */
#include "t.h"
int main(void) {
    xmlDocPtr d; xmlNodePtr r, k; xmlChar *v, *nm; const xmlChar *q, *p; xmlDictPtr dict; xmlNodeSetPtr s; xmlXPathContextPtr x; xmlXPathObjectPtr o;
    int i, len = 3; xsltStylesheetPtr st; xsltTransformContextPtr c; xmlXPathCompExprPtr e;
    t_init(); xsltSetGenericErrorFunc(NULL, t_quiet);
    d = t_doc("<r xmlns:p='urn:p' a='1' p:a='2'><z/><y/><x/></r>", "in.xml"); r = xmlDocGetRootElement(d);
    v = xsltGetNsProp(r, BAD_CAST "a", BAD_CAST "urn:p"); printf("nsprop %s\n", t_s(v)); if (v) xmlFree(v);
    v = xsltGetNsProp(r, BAD_CAST "zz", BAD_CAST "urn:p"); printf("none %s\n", t_s(v)); if (v) xmlFree(v);
    nm = xmlStrdup(BAD_CAST "p:loc"); q = xsltGetQNameURI(r, &nm); printf("qname %s %s\n", t_s(q), t_s(nm)); if (nm) xmlFree(nm);
    dict = xmlDictCreate(); q = xsltSplitQName(dict, BAD_CAST "p:loc", &p); printf("split %s %s\n", t_s(p), t_s(q));
    q = xsltSplitQName(dict, BAD_CAST "loc", &p); printf("split %s %s\n", t_s(p), t_s(q)); xmlDictFree(dict);
    i = xsltGetUTF8Char(BAD_CAST "\xC3\xA9z", &len); printf("utf8 %d len %d\n", i, len);
    x = xmlXPathNewContext(d); o = xmlXPathEvalExpression(BAD_CAST "/r/*", x); s = o->nodesetval; k = s->nodeTab[0]; s->nodeTab[0] = s->nodeTab[2]; s->nodeTab[2] = k;
    for (i = 0; i < s->nodeNr; i++) printf("%s ", t_s(s->nodeTab[i]->name));
    xsltDocumentSortFunction(s); for (i = 0; i < s->nodeNr; i++) printf("%s ", t_s(s->nodeTab[i]->name));
    printf("\n"); xmlXPathFreeObject(o); xmlXPathFreeContext(x);
    st = t_style(XSL("<xsl:variable name='g' select='5'/><xsl:template match='/'/>")); c = xsltNewTransformContext(st, d);
    c->globalVars = xmlHashCreate(20); /* what xsltApplyStylesheetUser does first */
    printf("globals %d\n", xsltEvalGlobalVariables(c)); c->node = r; c->inst = xmlDocGetRootElement(st->doc);
    e = xmlXPathCompile(BAD_CAST "concat($g, name(/*))"); v = xsltEvalXPathString(c, e); printf("eval %s\n", t_s(v)); if (v) xmlFree(v); xmlXPathFreeCompExpr(e);
    e = xmlXPathCompile(BAD_CAST "$g > 4"); printf("pred %d\n", xsltEvalXPathPredicate(c, e, NULL, 0)); xmlXPathFreeCompExpr(e);
    o = xsltVariableLookup(c, BAD_CAST "g", NULL); printf("lookup %g\n", o ? xmlXPathCastToNumber(o) : -1); xmlXPathFreeObject(o);
    printf("no var %d\n", xsltVariableLookup(c, BAD_CAST "h", NULL) == NULL);
    xsltFreeTransformContext(c); xsltFreeStylesheet(st); xmlFreeDoc(d);
    return t_done();
}
