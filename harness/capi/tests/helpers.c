/* Small functions for extension code: names, attributes, blanks, defaults, and taking registrations back. */
#include "t.h"
static void fn(xmlXPathParserContextPtr p, int n) { (void)n; valuePush(p, xmlXPathNewCString("x")); }
static void el(xsltTransformContextPtr c, xmlNodePtr n, xmlNodePtr i, xsltElemPreCompPtr p) { (void)n; (void)i; (void)p; xmlAddChild(c->insert, xmlNewText(BAD_CAST "el")); }
static void *mod_init(xsltTransformContextPtr c, const xmlChar *uri) { (void)c; printf("init %s\n", uri); return NULL; }
static void mod_end(xsltTransformContextPtr c, const xmlChar *uri, void *d) { (void)c; (void)d; printf("end %s\n", uri); }
static void err(void *c, const char *m, ...) { va_list a; (void)c; va_start(a, m); vprintf(m, a); va_end(a); }
static void qname(xsltStylesheetPtr st, xmlNodePtr n, const char *q) {
    const xmlChar *name = q ? xmlDictLookup(st->dict, BAD_CAST q, -1) : NULL; const xmlChar *uri = xsltGetQNameURI2(st, n, &name);
    printf("qname %s: uri=%s name=%s\n", q ? q : "null", t_s(uri), t_s(name));
}
static void prop(xsltStylesheetPtr st, xmlNodePtr n, const char *name, const char *ns) {
    const xmlChar *v = xsltGetCNsProp(st, n, BAD_CAST name, BAD_CAST ns);
    printf("prop %s {%s}: %s owned=%d\n", name, ns ? ns : "null", t_s(v), v ? xmlDictOwns(st->dict, v) : -1);
    if (v && !xmlDictOwns(st->dict, v)) xmlFree((void *)v);
}
int main(void) {
    static const char *blanks[] = {"", " \t\r\n", " x", "\xc2\xa0", "\x0b"}; xmlDocPtr in, d, res; xsltStylesheetPtr st; xmlNodePtr r; xsltTransformContextPtr c; int i;
    t_init(); xsltSetGenericErrorFunc(NULL, err); xmlSetGenericErrorFunc(NULL, t_quiet);
    printf("blank: %d", xsltIsBlank(NULL)); for (i = 0; i < 5; i++) printf(" %d", xsltIsBlank(BAD_CAST blanks[i])); printf("\n");
    in = t_doc("<r/>", "in.xml");
    st = t_style("<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' extension-element-prefixes='e'><xsl:output omit-xml-declaration='yes'/>"
        "<xsl:template match='/'><o><xsl:if test='function-available(\"e:f\")'>f</xsl:if><xsl:if test='element-available(\"e:el\")'>e</xsl:if></o></xsl:template></xsl:stylesheet>");
    d = xmlReadMemory("<!DOCTYPE p:a [<!ATTLIST p:a p:def CDATA 'dtd' plain CDATA 'pl'>]><p:a xmlns:p='urn:p' xmlns:q='urn:q' x='1' q:y='&lt;2' p:z='' q:x='3'/>", 140, "d.xml", NULL, 0);
    if (!d) { d = t_doc("<p:a xmlns:p='urn:p' xmlns:q='urn:q' x='1' q:y='&lt;2' p:z='' q:x='3'/>", "d.xml"); printf("plain\n"); }
    r = xmlDocGetRootElement(d);
    prop(st, r, "x", NULL); prop(st, r, "x", "urn:p"); prop(st, r, "x", "urn:q"); prop(st, r, "y", "urn:q"); prop(st, r, "z", "urn:p"); prop(st, r, "y", "urn:p");
    prop(st, r, "def", "urn:p"); prop(st, r, "none", NULL); prop(st, NULL, "x", "urn:q"); prop(NULL, r, "x", "urn:q") ;
    qname(st, r, "a"); qname(st, r, "q:b"); qname(st, r, "xml:lang"); qname(st, r, "xml:"); qname(st, r, "no:b"); qname(st, NULL, "q:b"); qname(st, r, ""); qname(st, r, NULL); qname(st, r, "q:"); qname(st, r, "q:b:c");
    printf("errors=%d null=%d\n", st->errors, xsltGetQNameURI2(st, r, NULL) != NULL); st->errors = 0;
    printf("xinclude: %d", xsltGetXIncludeDefault()); xsltSetXIncludeDefault(5); printf(" %d", xsltGetXIncludeDefault());
    c = xsltNewTransformContext(st, in); printf(" context=%d", c->xinclude); xsltFreeTransformContext(c);
    xsltSetXIncludeDefault(0); c = xsltNewTransformContext(st, in); printf(" %d %d\n", xsltGetXIncludeDefault(), c->xinclude); xsltFreeTransformContext(c);
    printf("nothing there: %d %d %d\n", xsltUnregisterExtModule(BAD_CAST "urn:e"), xsltUnregisterExtModuleElement(BAD_CAST "el", BAD_CAST "urn:e"), xsltUnregisterExtModuleFunction(BAD_CAST "f", BAD_CAST "urn:e"));
    xsltRegisterExtModule(BAD_CAST "urn:e", mod_init, mod_end); xsltRegisterExtModuleElement(BAD_CAST "el", BAD_CAST "urn:e", NULL, el); xsltRegisterExtModuleFunction(BAD_CAST "f", BAD_CAST "urn:e", fn);
    for (i = 0; i < 2; i++) {
        res = xsltApplyStylesheet(st, in, NULL); t_show(i ? "unregistered" : "registered", res, st); if (res) xmlFreeDoc(res);
        printf("lookup: %d %d\n", xsltExtModuleElementLookup(BAD_CAST "el", BAD_CAST "urn:e") != NULL, xsltExtModuleFunctionLookup(BAD_CAST "f", BAD_CAST "urn:e") != NULL);
        if (!i) printf("unregister: %d %d %d\n", xsltUnregisterExtModule(BAD_CAST "urn:e"), xsltUnregisterExtModuleElement(BAD_CAST "el", BAD_CAST "urn:e"), xsltUnregisterExtModuleFunction(BAD_CAST "f", BAD_CAST "urn:e"));
    }
    printf("again: %d %d null: %d %d %d\n", xsltUnregisterExtModule(BAD_CAST "urn:e"), xsltUnregisterExtModuleElement(BAD_CAST "el", BAD_CAST "urn:e"),
        xsltUnregisterExtModule(NULL), xsltUnregisterExtModuleElement(NULL, BAD_CAST "urn:e"), xsltUnregisterExtModuleElement(BAD_CAST "el", NULL));
    xmlFreeDoc(d); xmlFreeDoc(in); xsltFreeStylesheet(st);
    return t_done();
}
