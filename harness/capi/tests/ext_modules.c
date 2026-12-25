/* What a module with a precompute function sees, also for elements in imported and included files. */
#include "t.h"
#include <libxslt/preproc.h>
typedef struct { xsltElemPreComp base; char note[32]; } my_comp;
static int freed;
static void my_free(xsltElemPreCompPtr c) { freed++; xmlFree(c); }
static const char *base(const xmlChar *u) { const char *p = u ? strrchr((const char *)u, '/') : NULL; return p ? p + 1 : t_s(u); }
static void el_show(xsltTransformContextPtr c, xmlNodePtr node, xmlNodePtr inst, xsltElemPreCompPtr comp) {
    xmlNodePtr old = c->insert, w; xmlChar *v, *b; (void)node;
    if (!inst) { printf("no instruction\n"); return; }
    w = xmlNewChild(old, NULL, BAD_CAST "show", NULL);
    v = xsltEvalAttrValueTemplate(c, inst, BAD_CAST "by", NULL); xmlNewProp(w, BAD_CAST "by", v); if (v) xmlFree(v);
    xmlNewProp(w, BAD_CAST "parent", inst->parent->name); xmlNewProp(w, BAD_CAST "ns", inst->ns->href);
    b = xmlNodeGetBase(inst->doc, inst); printf("run %s line %ld in %s of %s, same instruction %d, func %d, type %d\n", inst->name, xmlGetLineNo(inst), base(b), base(inst->doc->URL), c->inst == inst, comp->func == (xsltTransformFunction)el_show, comp->type == XSLT_FUNC_EXTENSION); if (b) xmlFree(b);
    if (comp->inst != inst) printf("another instruction in the compiled form\n");
    if (xmlStrEqual(inst->name, BAD_CAST "own")) xmlNewProp(w, BAD_CAST "note", BAD_CAST ((my_comp *)comp)->note);
    c->insert = w; xsltApplyOneTemplate(c, node, inst->children, NULL, NULL); c->insert = old;
}
static xsltElemPreCompPtr pre(xsltStylesheetPtr s, xmlNodePtr inst, xsltTransformFunction f) {
    my_comp *m = xmlMalloc(sizeof *m); xmlChar *by = xmlGetProp(inst, BAD_CAST "by");
    memset(m, 0, sizeof *m); snprintf(m->note, sizeof m->note, "by=%s", t_s(by));
    printf("precompute %s %s in %s, main %d, function %d\n", inst->name, t_s(by), base(inst->doc->URL), s->parent == NULL, f == el_show); if (by) xmlFree(by);
    xsltInitElemPreComp(&m->base, s, inst, f, my_free); return &m->base;
}
static xsltElemPreCompPtr pre_none(xsltStylesheetPtr s, xmlNodePtr inst, xsltTransformFunction f) { (void)s; (void)f; printf("precompute nothing for %s\n", inst->name); return NULL; }
static void *m_init(xsltTransformContextPtr c, const xmlChar *uri) { (void)c; (void)uri; return NULL; }
static void *s_init(xsltStylesheetPtr s, const xmlChar *uri) { printf("style init %s main %d\n", t_s(uri), s->parent == NULL); return (void *)"sdata"; }
static void s_shut(xsltStylesheetPtr s, const xmlChar *uri, void *d) { (void)s; printf("style shutdown %s %s, forms freed %d\n", t_s(uri), t_s(d), freed); }
#define HEAD "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' extension-element-prefixes='e'>\n"
int main(void) {
    xsltStylesheetPtr st; xmlDocPtr in, res; const xmlChar *u = BAD_CAST "urn:e"; xsltTransformContextPtr c;
    t_init(); xsltSetGenericErrorFunc(NULL, t_quiet);
    printf("%d", xsltRegisterExtModuleFull(u, m_init, NULL, s_init, s_shut));
    printf("%d", xsltRegisterExtModuleElement(BAD_CAST "own", u, pre, el_show));
    printf("%d", xsltRegisterExtModuleElement(BAD_CAST "none", u, pre_none, el_show));
    printf("%d\n", xsltRegisterExtModuleElement(BAD_CAST "plain", u, NULL, el_show));
    printf("lookup: %d %d %d\n", xsltExtModuleElementPreComputeLookup(BAD_CAST "own", u) == pre, xsltExtModuleElementPreComputeLookup(BAD_CAST "plain", u) == NULL, xsltExtModuleElementPreComputeLookup(BAD_CAST "gone", u) == NULL);
    t_put("ext_inc.xsl", HEAD "<xsl:template name='inc'><in>\n<e:own by='{1+1}'><b/></e:own><e:plain by='p'/></in></xsl:template></xsl:stylesheet>");
    t_put("ext_imp.xsl", HEAD "<xsl:template name='imp'>\n\n<im><e:own by='{name()}i'><xsl:value-of select='.'/><e:none by='n'/></e:own></im></xsl:template></xsl:stylesheet>");
    in = t_doc("<r><i>1</i></r>", "in.xml");
    st = t_style(HEAD "<xsl:import href='ext_imp.xsl'/><xsl:include href='ext_inc.xsl'/><e:own by='top'/>\n<xsl:variable name='g'><e:own by='global'/></xsl:variable><xsl:template match='/'><o><e:plain by='1'/><e:none by='2'/>\n<e:own by='3'>t</e:own><xsl:call-template name='inc'/><xsl:call-template name='imp'/><xsl:copy-of select='$g'/></o></xsl:template></xsl:stylesheet>");
    if (!st) { printf("no stylesheet\n"); return 1; }
    printf("data: %s %s\n", t_s(xsltStyleGetExtData(st, u)), t_s(xsltStyleGetExtData(st, BAD_CAST "urn:none")));
    res = xsltApplyStylesheet(st, in, NULL); t_show("modules", res, st); xmlFreeDoc(res);
    res = xsltApplyStylesheet(st, in, NULL); t_show("again", res, st); xmlFreeDoc(res);
    c = xsltNewTransformContext(st, in); printf("context element: %d\n", xsltRegisterExtElement(c, BAD_CAST "plain", u, el_show));
    res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); t_show("context", res, st); xmlFreeDoc(res); xsltFreeTransformContext(c);
    xsltFreeStylesheet(st); printf("forms freed %d\n", freed);
    st = t_style(XSL("<xsl:template match='/'><o/></xsl:template>"));
    printf("lazy: %s", t_s(xsltStyleGetExtData(st, u))); printf(" %s\n", t_s(xsltStyleGetExtData(st, u)));
    { xmlNodePtr n = xmlNewDocNode(st->doc, NULL, BAD_CAST "own", NULL); xsltElemPreCompPtr p;
      printf("no namespace: %d\n", xsltPreComputeExtModuleElement(st, n) == NULL);
      xmlSetNs(n, xmlNewNs(n, u, BAD_CAST "e")); p = xsltPreComputeExtModuleElement(st, n); printf("by hand: %d", p != NULL && p->inst == n);
      p = xsltNewElemPreComp(st, n, el_show); printf(" %d %d\n", p->func == el_show, p->inst == n);
      xmlFreeNode(n); /* before its document */ xsltFreeStylesheet(st); }
    xmlFreeDoc(in); remove("ext_inc.xsl"); remove("ext_imp.xsl");
    return t_done();
}
