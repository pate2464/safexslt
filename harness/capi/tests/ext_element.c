/* Extension elements and modules written in C: they get the context and write straight into the result tree. */
#include "t.h"
#define E_XSL(body) "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' extension-element-prefixes='e'><xsl:template match='/'>" body "</xsl:template></xsl:stylesheet>"
static void el_wrap(xsltTransformContextPtr c, xmlNodePtr node, xmlNodePtr inst, xsltElemPreCompPtr comp) {
    xmlNodePtr old = c->insert, w = xmlNewChild(old, NULL, BAD_CAST "wrapped", NULL);
    xmlChar *v = xsltEvalAttrValueTemplate(c, inst, BAD_CAST "by", NULL); (void)comp;
    xmlNewProp(w, BAD_CAST "by", v); if (v) xmlFree(v);
    xmlNewProp(w, BAD_CAST "node", node->name);
    c->insert = w; xsltApplyOneTemplate(c, node, inst->children, NULL, NULL); c->insert = old;
}
static void el_stop(xsltTransformContextPtr c, xmlNodePtr node, xmlNodePtr inst, xsltElemPreCompPtr comp) {
    (void)node; (void)comp; xsltTransformError(c, NULL, inst, "stopped by host\n"); c->state = XSLT_STATE_STOPPED;
}
static void el_data(xsltTransformContextPtr c, xmlNodePtr n, xmlNodePtr inst, xsltElemPreCompPtr comp) {
    (void)n; (void)comp; xmlNewTextChild(c->insert, NULL, BAD_CAST "data", (xmlChar *)xsltGetExtData(c, inst->ns->href));
}
static void *m_init(xsltTransformContextPtr c, const xmlChar *uri) { (void)c; printf("init %s\n", t_s(uri)); return (void *)"data"; }
static void m_shut(xsltTransformContextPtr c, const xmlChar *uri, void *d) { (void)c; printf("shutdown %s %s\n", t_s(uri), (char *)d); }
static void *s_init(xsltStylesheetPtr s, const xmlChar *uri) { (void)s; printf("style init %s\n", t_s(uri)); return (void *)"sdata"; }
static void s_shut(xsltStylesheetPtr s, const xmlChar *uri, void *d) { (void)s; printf("style shutdown %s %s\n", t_s(uri), (char *)d); }
int main(void) {
    xsltStylesheetPtr st; xmlDocPtr in, res; const xmlChar *u = BAD_CAST "urn:e";
    t_init(); xsltSetGenericErrorFunc(NULL, t_quiet);
    printf("%d", xsltRegisterExtModuleFull(u, m_init, m_shut, s_init, s_shut));
    printf("%d", xsltRegisterExtModuleElement(BAD_CAST "wrap", u, NULL, el_wrap));
    printf("%d", xsltRegisterExtModuleElement(BAD_CAST "stop", u, NULL, el_stop));
    printf("%d\n", xsltRegisterExtModuleElement(BAD_CAST "data", u, NULL, el_data));
    in = t_doc("<r><i>1</i></r>", "in.xml");
    st = t_style(E_XSL("<xsl:variable name='v' select='7'/><o av='{element-available(\"e:wrap\")}'><xsl:for-each select='//i'><e:wrap by='{$v + 1}'><in><xsl:value-of select='.'/>-<xsl:value-of select='$v'/></in></e:wrap></xsl:for-each><e:data/><e:unknown><xsl:fallback>fb</xsl:fallback></e:unknown></o>"));
    res = xsltApplyStylesheet(st, in, NULL); t_show("el", res, st); xmlFreeDoc(res); xsltFreeStylesheet(st);
    st = t_style(E_XSL("<o><e:stop/><after/></o>"));
    res = xsltApplyStylesheet(st, in, NULL); t_show("stop", res, st); xmlFreeDoc(res); xsltFreeStylesheet(st); xmlFreeDoc(in);
    return t_done();
}
