/* A host's own sort function: what it is handed, and that the order it leaves is the order used. */
#include "t.h"
static int depth = 0;
static const char *nodename(xmlNodePtr n) {
    if (!n) return "(none)";
    return n->type == XML_DOCUMENT_NODE ? "/" : t_s(n->name);
}
static void list(const char *label, xmlNodeSetPtr s) {
    int i; printf("%s:", label);
    for (i = 0; s && i < s->nodeNr; i++) { xmlChar *v = xmlNodeGetContent(s->nodeTab[i]); printf(" %s=%s", nodename(s->nodeTab[i]), t_s(v)); xmlFree(v); }
    printf("\n");
}
static void describe(xsltTransformContextPtr c, xmlNodePtr *sorts, int n) {
    int i;
    printf("%d sort(s) at %s, state %d\n", n, nodename(c->node), c->state); list("  list", c->nodeList);
    for (i = 0; i < n; i++) {
        xsltStylePreCompPtr p = sorts[i]->psvi;
        printf("  %s: type %d inst %d select %s stype %s/%d number %d order %s/%d descending %d lang %s/%d case-order %s lower %d\n", (const char *)sorts[i]->name,
            p->type, p->inst == sorts[i], t_s(p->select), t_s(p->stype), p->has_stype, p->number, t_s(p->order), p->has_order, p->descending, t_s(p->lang), p->has_lang, t_s(p->case_order), p->lower_first);
    }
}
static void keys(xsltTransformContextPtr c, xmlNodePtr sort) {
    int i, n = c->nodeList->nodeNr; xmlXPathObjectPtr *r = xsltComputeSortResult(c, sort);
    printf("  keys:"); if (!r) { printf(" none\n"); return; }
    for (i = 0; i < n; i++) {
        if (!r[i]) printf(" NULL"); else if (r[i]->type == XPATH_NUMBER) printf(" %g#%d", r[i]->floatval, r[i]->index); else printf(" '%s'#%d", t_s(r[i]->stringval), r[i]->index);
        xmlXPathFreeObject(r[i]);
    }
    xmlFree(r); printf("\n");
}
/* Turns the list round. */
static void s_reverse(xsltTransformContextPtr c, xmlNodePtr *sorts, int n) {
    int i, len = c->nodeList->nodeNr; describe(c, sorts, n);
    for (i = 0; i < n; i++) keys(c, sorts[i]);
    for (i = 0; i < len / 2; i++) { xmlNodePtr t = c->nodeList->nodeTab[i]; c->nodeList->nodeTab[i] = c->nodeList->nodeTab[len - 1 - i]; c->nodeList->nodeTab[len - 1 - i] = t; }
}
/* Lets the library sort, then looks at the order. */
static void s_wrap(xsltTransformContextPtr c, xmlNodePtr *sorts, int n) { depth++; xsltDefaultSortFunction(c, sorts, n); printf("wrapped %d", depth); list("", c->nodeList); }
/* Evaluates the attributes that are only known now. */
static void s_attrs(xsltTransformContextPtr c, xmlNodePtr *sorts, int n) {
    static const char *names[] = {"data-type", "order", "case-order", "lang"}; int i, j;
    for (i = 0; i < n; i++) for (j = 0; j < 4; j++) {
        xmlChar *v = xsltEvalAttrValueTemplate(c, sorts[i], BAD_CAST names[j], XSLT_NAMESPACE);
        printf("  %s=%s", names[j], t_s(v)); if (v) xmlFree(v);
    }
    printf("\n");
}
static void s_stop(xsltTransformContextPtr c, xmlNodePtr *sorts, int n) { (void)sorts; (void)n; c->state = XSLT_STATE_STOPPED; }
static void s_drop(xsltTransformContextPtr c, xmlNodePtr *sorts, int n) { (void)sorts; (void)n; c->nodeList->nodeNr = 1; }
static xmlDocPtr input;
static void run(const char *label, xsltStylesheetPtr st, xsltSortFunc global, xsltSortFunc own) {
    xmlDocPtr res; xsltTransformContextPtr c = xsltNewTransformContext(st, input);
    printf("-- %s\n", label); xsltSetSortFunc(global); xsltSetCtxtSortFunc(c, own);
    res = xsltApplyStylesheetUser(st, input, NULL, NULL, NULL, c); printf("state %d\n", c->state);
    t_show("result", res, st); if (res) xmlFreeDoc(res);
    xsltFreeTransformContext(c); xsltSetSortFunc(NULL);
}
#define V "<v><xsl:value-of select='.'/></v>"
int main(void) {
    xsltStylesheetPtr st;
    t_init(); xmlSetGenericErrorFunc(NULL, t_quiet); xsltSetGenericErrorFunc(NULL, t_quiet);
    input = t_doc("<r o='descending' t='number'><i n='2'>b</i><i n='10'>a</i><i n='1'>C</i><i n='2'>A</i></r>", "in.xml");
    st = t_style(XSL("<xsl:template match='/r'><o><xsl:for-each select='i'><xsl:sort select='@n' data-type='number' order='descending'/><xsl:sort lang='en' case-order='lower-first'/>" V "</xsl:for-each></o></xsl:template>"));
    run("reverse, global", st, s_reverse, NULL); run("reverse, context", st, s_wrap, s_reverse); run("wrap", st, s_wrap, NULL);
    run("default", st, NULL, NULL); run("stop", st, s_stop, NULL); run("drop", st, s_drop, NULL); xsltFreeStylesheet(st);
    st = t_style(XSL("<xsl:variable name='f' select='1'/><xsl:template match='/r'><xsl:variable name='k' select='\"n\"'/><o><xsl:apply-templates select='i'><xsl:sort select='@*[name()=$k]*$f' data-type='{@t}' order='{@o}'/></xsl:apply-templates></o></xsl:template><xsl:template match='i'>" V "</xsl:template>"));
    run("templates: reverse", st, s_reverse, NULL); run("templates: wrap", st, s_wrap, NULL); run("templates: attributes", st, s_attrs, NULL); xsltFreeStylesheet(st);
    st = t_style(XSL("<xsl:template match='/r'><o><xsl:for-each select='i/@n'><xsl:sort/>" V "</xsl:for-each><xsl:for-each select='i[1]'><xsl:sort select='@n'/>" V "</xsl:for-each>"
        "<xsl:for-each select='i'><xsl:sort select='.'/><w><xsl:for-each select='../i'><xsl:sort select='@n'/>" V "</xsl:for-each></w></xsl:for-each></o></xsl:template>"));
    run("attributes, one node, nested: wrap", st, s_wrap, NULL); run("attributes, one node, nested: reverse", st, s_reverse, NULL); xsltFreeStylesheet(st);
    st = t_style(XSL("<xsl:template match='/r'><o><xsl:for-each select='document(\"\")//xsl:sort/@order | document(\"\")//xsl:sort/@lang'><xsl:sort select='.'/>" V "</xsl:for-each><xsl:for-each select='i'><xsl:sort select='$nothing'/>" V "</xsl:for-each></o></xsl:template>"));
    run("failing key: wrap", st, s_wrap, NULL); xsltFreeStylesheet(st);
    t_put("inc.xsl", XSL("<xsl:template match='i'><n><xsl:for-each select='../i'><xsl:sort select='.' order='descending' case-order='upper-first'/>" V "</xsl:for-each></n></xsl:template>"));
    t_put("main.xsl", XSL("<xsl:include href='inc.xsl'/><xsl:template match='/r'><o><xsl:apply-templates select='i[1]'/></o></xsl:template>"));
    st = xsltParseStylesheetFile(BAD_CAST "main.xsl");
    if (st) { run("included: reverse", st, s_reverse, NULL); run("included: wrap", st, s_wrap, NULL); run("included: attributes", st, s_attrs, NULL); xsltFreeStylesheet(st); }
    xmlFreeDoc(input);
    return t_done();
}
