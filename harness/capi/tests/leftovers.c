/* Helpers that few programs call: filling a stylesheet made by hand, attributes of a template, locales, clocks. */
#include "t.h"
#include <libxslt/attributes.h>
#include <libxslt/xsltlocale.h>
static void el_attrs(xsltTransformContextPtr c, xmlNodePtr node, xmlNodePtr inst, xsltElemPreCompPtr comp) {
    xmlNodePtr w = xmlNewChild(c->insert, NULL, BAD_CAST "w", NULL); xmlAttrPtr a, first; int found = -1; const xmlChar *s; (void)node; (void)comp;
    if (xmlStrEqual(inst->name, BAD_CAST "all")) { first = xsltAttrListTemplateProcess(c, w, inst->properties); printf("list: %d\n", first == w->properties); }
    else { xmlNewProp(w, BAD_CAST "a", BAD_CAST "old"); for (a = inst->properties; a; a = a->next) { first = xsltAttrTemplateProcess(c, w, a); printf("one: %s\n", first ? t_s(first->name) : "none"); } }
    s = xsltEvalStaticAttrValueTemplate(c->style, inst, BAD_CAST "a", NULL, &found); printf("static a: %s %d", t_s(s), found);
    s = xsltEvalStaticAttrValueTemplate(c->style, inst, BAD_CAST "b", NULL, &found); printf(", b: %s %d", t_s(s), found);
    s = xsltEvalStaticAttrValueTemplate(c->style, inst, BAD_CAST "gone", NULL, &found); printf(", gone: %s %d\n", t_s(s), found);
    if (inst->children && inst->children->type == XML_ELEMENT_NODE) { w = xmlNewChild(c->insert, NULL, BAD_CAST "inner", NULL); xsltAttrListTemplateProcess(c, w, inst->children->properties); xsltAttrTemplateProcess(c, w, inst->children->properties); }
    printf("nothing: %d %d\n", xsltAttrListTemplateProcess(c, w, NULL) == NULL, xsltAttrTemplateProcess(c, NULL, inst->properties) == NULL);
}
int main(void) {
    xsltStylesheetPtr st; xmlDocPtr in, d, res; long t1, t2; void *loc; xsltTransformContextPtr c;
    t_init(); xsltSetGenericErrorFunc(NULL, t_quiet);
    in = t_doc("<r><i>1</i>  <k>  </k></r>", "in.xml");
    st = xsltNewStylesheet(); printf("new: %d %d %d %d %d %d\n", st->principal == st, st->doc == NULL, st->omitXmlDeclaration, st->indent, st->standalone, st->dict != NULL);
    d = t_doc(XSL("<xsl:strip-space elements='r'/><xsl:template match='/'><o><xsl:value-of select='//i'/></o></xsl:template>"), "style.xsl");
    printf("user: %d", xsltParseStylesheetUser(st, d)); printf(" %d %d\n", st->doc == d, st->principal == st);
    res = xsltApplyStylesheet(st, in, NULL); t_show("by hand", res, st); xmlFreeDoc(res);
    c = xsltNewTransformContext(st, in); xsltApplyStripSpaces(c, xmlDocGetRootElement(in)); { xmlChar *b; int n; xmlDocDumpMemory(in, &b, &n); printf("stripped: %s", b); xmlFree(b); }
    xsltFreeTransformContext(c); xsltFreeStylesheet(st);
    st = xsltNewStylesheet(); xsltFreeStylesheet(st);
    st = xsltNewStylesheet(); d = t_doc("<bad/>", "bad.xsl"); printf("bad: %d", xsltParseStylesheetUser(st, d)); printf(" %d\n", st->doc == NULL); xsltFreeStylesheet(st); xmlFreeDoc(d);
    st = xsltNewStylesheet(); d = t_doc(XSL("<xsl:template match='/'><p/></xsl:template>"), "p.xsl"); printf("process: %d", xsltParseStylesheetProcess(st, d) == st); printf(" %d %d\n", xsltParseStylesheetUser(NULL, d), xsltParseStylesheetProcess(st, NULL) == NULL); xmlFreeDoc(d); st->doc = NULL; xsltFreeStylesheet(st);
    xsltRegisterExtModuleElement(BAD_CAST "all", BAD_CAST "urn:e", NULL, el_attrs); xsltRegisterExtModuleElement(BAD_CAST "each", BAD_CAST "urn:e", NULL, el_attrs);
    st = t_style("<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' xmlns:n='urn:n' extension-element-prefixes='e'><xsl:template match='/'><xsl:variable name='v' select='7'/><o>"
        "<e:all a='plain' b='{$v}-{name(*)}' c='' n:d='{{x}}' xsl:exclude-result-prefixes='n'/><e:each a='new' b='{$v + 1}' n:d='y'><in a='{$v + 1}' b='{{x}}' n:c='{name(*)}!' xsl:use-attribute-sets=''/></e:each></o></xsl:template></xsl:stylesheet>");
    res = xsltApplyStylesheet(st, in, NULL); t_show("attributes", res, st); xmlFreeDoc(res); xsltFreeStylesheet(st);
    printf("status: %d\n", xsltGetDebuggerStatus());
    printf("trace: %d", xsltDebugGetDefaultTrace() == XSLT_TRACE_ALL); xsltDebugSetDefaultTrace(XSLT_TRACE_NONE); printf(" %d\n", xsltDebugGetDefaultTrace()); xsltDebugSetDefaultTrace(XSLT_TRACE_ALL);
    printf("clock: %ld", xsltTimestamp()); t1 = xsltTimestamp(); xsltCalibrateAdjust(0); t2 = xsltTimestamp(); printf(" %d\n", t2 >= t1 && t2 - t1 < 100000);
    loc = xsltNewLocale(NULL, 0); printf("locale: %d", loc == NULL); printf(" %d %d\n", xsltLocaleStrcmp(NULL, BAD_CAST "a", BAD_CAST "b") < 0, xsltLocaleStrcmp(NULL, BAD_CAST "b", BAD_CAST "b")); xsltFreeLocales();
    printf("template: %d\n", xsltTemplateProcess(NULL, in->children) == NULL);
    printf("known: %d", xsltExtModuleElementLookup(BAD_CAST "all", BAD_CAST "urn:e") == el_attrs); xsltCleanupGlobals(); printf(" %d\n", xsltExtModuleElementLookup(BAD_CAST "all", BAD_CAST "urn:e") == NULL);
    xmlFreeDoc(in); return t_done();
}
