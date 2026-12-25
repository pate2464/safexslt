/* What an XPath expression sees that extension code evaluates with the run's own context: variables, the functions of XSLT, functions of the host. */
#include "t.h"
#include <libxml/xpathInternals.h>
#include <libxslt/functions.h>
#include <libxslt/variables.h>
#include <libxslt/keys.h>
#include <libxslt/imports.h>
static void err(void *c, const char *m, ...) { va_list a; (void)c; va_start(a, m); printf("err: "); vprintf(m, a); va_end(a); }
static void show(const char *label, xmlXPathObjectPtr o) {
    int k; printf("%s: ", label);
    if (!o) { printf("none\n"); return; }
    if (o->type == XPATH_NODESET || o->type == XPATH_XSLT_TREE) {
        xmlNodeSetPtr s = o->nodesetval; xmlChar *t = xmlXPathCastToString(o);
        printf("%s %d [%s]", o->type == XPATH_NODESET ? "nodes" : "tree", s ? s->nodeNr : 0, t_s(t)); xmlFree(t);
        for (k = 0; s && k < s->nodeNr; k++) printf(" %d:%s", s->nodeTab[k]->type, s->nodeTab[k]->type == XML_ELEMENT_NODE || s->nodeTab[k]->type == XML_ATTRIBUTE_NODE ? t_s(s->nodeTab[k]->name) : "");
        printf("\n");
    } else { xmlChar *t = xmlXPathCastToString(o); printf("%d [%s]\n", o->type, t_s(t)); xmlFree(t); }
    xmlXPathFreeObject(o);
}
static void setup(xsltTransformContextPtr c, xmlNodePtr n, xmlNodePtr i, xmlNsPtr **l) {
    int k = 0; *l = xmlGetNsList(i->doc, i); while (*l && (*l)[k]) k++;
    c->xpathCtxt->node = n; c->xpathCtxt->namespaces = *l; c->xpathCtxt->nsNr = k;
}
static void el_eval(xsltTransformContextPtr c, xmlNodePtr n, xmlNodePtr i, xsltElemPreCompPtr p) {
    static const char *t[] = {"$v", "$n", "$t", "$g", "$gt", "$e:q", "count($n | i)", "string($t/b)", "key('k', '2')", "key('k', $n/@id)", "key('e:k', 'x')", "current()", "name(current())", "document('')/*/@version",
        "document('')//e:data", "count(document('') | document(''))", "generate-id() = generate-id(.)", "generate-id(i) = generate-id($n)", "format-number(1234.5, '#,##0.00')", "format-number(1234.5, '#.##0,00', 'de')",
        "system-property('xsl:version')", "element-available('xsl:if')", "element-available('xsl:nope')", "function-available('key')", "function-available('e:f')", "function-available('nope')", "unparsed-entity-uri('pic')",
        "e:f(i, 'a', 2)", "h:mine(3)", "i[key('k', @id)]", "position()", "last()"};
    static const char *b[] = {"$none", "$e:none", "key('k')", "format-number(1)", "generate-id(1)", "nope()"};
    int k, bad = xmlHasProp(i, BAD_CAST "bad") != NULL; xmlNsPtr *l; xmlNsPtr *old = c->xpathCtxt->namespaces; int nr = c->xpathCtxt->nsNr; xmlNodePtr on = c->xpathCtxt->node; (void)p;
    setup(c, n, i, &l);
    for (k = 0; k < (bad ? 6 : 32); k++) show(bad ? b[k] : t[k], xmlXPathEval(BAD_CAST (bad ? b[k] : t[k]), c->xpathCtxt));
    c->xpathCtxt->namespaces = old; c->xpathCtxt->nsNr = nr; c->xpathCtxt->node = on; if (l) xmlFree(l);
    printf("state=%d\n", c->state);
}
static void el_direct(xsltTransformContextPtr c, xmlNodePtr n, xmlNodePtr i, xsltElemPreCompPtr p) {
    xmlNodeSetPtr s; (void)i; (void)p;
    show("variable v", xsltXPathVariableLookup(c, BAD_CAST "v", NULL)); show("variable g", xsltVariableLookup(c, BAD_CAST "g", NULL)); show("variable v again", xsltVariableLookup(c, BAD_CAST "v", NULL));
    show("variable q", xsltXPathVariableLookup(c, BAD_CAST "q", BAD_CAST "urn:e")); printf("null: %d %d\n", !xsltXPathVariableLookup(NULL, BAD_CAST "v", NULL), !xsltXPathVariableLookup(c, NULL, NULL));
    s = xsltGetKey(c, BAD_CAST "k", NULL, BAD_CAST "2"); printf("key: %d %s\n", s ? s->nodeNr : -1, s && s->nodeNr ? t_s(s->nodeTab[0]->name) : "none");
    s = xsltGetKey(c, BAD_CAST "k", NULL, BAD_CAST "none"); printf("no value: %d\n", s == NULL); s = xsltGetKey(c, BAD_CAST "zz", NULL, BAD_CAST "2"); printf("no key: %d\n", s == NULL);
    printf("space: %d %d %d\n", xsltNeedElemSpaceHandling(c), xsltFindElemSpaceHandling(c, n), xsltFindElemSpaceHandling(c, xmlDocGetRootElement(n->doc)));
    printf("prefix: %d %d uri: %d %d\n", xsltCheckExtPrefix(c->style, BAD_CAST "e"), xsltCheckExtPrefix(c->style, BAD_CAST "urn:e"), xsltCheckExtURI(c->style, BAD_CAST "urn:e"), xsltCheckExtURI(c->style, BAD_CAST "urn:no"));
    printf("prefix h: %d null: %d %d %d\n", xsltCheckExtPrefix(c->style, BAD_CAST "h"), xsltCheckExtPrefix(c->style, NULL), xsltCheckExtURI(c->style, NULL), xsltCheckExtURI(NULL, BAD_CAST "u"));
}
static void el_params(xsltTransformContextPtr c, xmlNodePtr n, xmlNodePtr i, xsltElemPreCompPtr p) {
    xsltStackElem a, b; (void)i; (void)p; memset(&a, 0, sizeof a); memset(&b, 0, sizeof b);
    a.name = xmlDictLookup(c->dict, BAD_CAST "p", -1); a.value = xmlXPathNewCString("given"); a.computed = 1; a.next = &b;
    b.name = xmlDictLookup(c->dict, BAD_CAST "q", -1); b.nameURI = xmlDictLookup(c->dict, BAD_CAST "urn:e", -1); b.value = xmlXPathNewNodeSet(n); b.computed = 1;
    for (n = n->children; n; n = n->next) if (n->type == XML_ELEMENT_NODE) { xsltProcessOneNode(c, n, &a); xsltProcessOneNode(c, n, NULL); }
    xmlXPathFreeObject(a.value); xmlXPathFreeObject(b.value);
}
static void fn_mine(xmlXPathParserContextPtr p, int n) { double d = n == 1 ? xmlXPathPopNumber(p) : -1; xmlXPathReturnNumber(p, d * 2); }
static void fn_f(xmlXPathParserContextPtr p, int n) { (void)n; xmlXPathFreeObject(valuePop(p)); xmlXPathFreeObject(valuePop(p)); (void)0; xmlXPathReturnNumber(p, 7 + 0 * n); }
static void fn_f3(xmlXPathParserContextPtr p, int n) { if (n == 3) xmlXPathFreeObject(valuePop(p)); fn_f(p, n); }
static void fn_doc(xmlXPathParserContextPtr p, int n) { printf("document called with %d\n", n); xsltDocumentFunction(p, n); }
static void fn_id(xmlXPathParserContextPtr p, int n) { (void)n; if (n) xmlXPathFreeObject(valuePop(p)); xmlXPathReturnString(p, xmlStrdup(BAD_CAST "own")); }
static int depth;
static void fn_inside(xmlXPathParserContextPtr p, int n) {
    xsltTransformContextPtr c = xsltXPathGetTransformContext(p); xmlXPathContextPtr x = p->context; xmlXPathCompExprPtr e; xmlChar *s; int k; (void)n;
    static const char *t[] = {"$v", "string($t)", "key('k', '2')", "document('')//e:data", "name(current())", "generate-id(i) = generate-id($n)", "h:mine(2)"};
    for (k = 0; k < 7; k++) show(t[k], xmlXPathEval(BAD_CAST t[k], x));
    e = xmlXPathCompile(BAD_CAST "concat($v, '-', name())"); s = xsltEvalXPathString(c, e); printf("string: [%s]\n", t_s(s)); if (s) xmlFree(s); xmlXPathFreeCompExpr(e);
    s = xsltEvalTemplateString(c, c->node, c->inst->prev); printf("template: [%s]\n", t_s(s)); if (s) xmlFree(s);
    s = xsltAttrTemplateValueProcess(c, BAD_CAST "{$v}!"); printf("avt: [%s]\n", t_s(s)); if (s) xmlFree(s);
    if (depth++ < 2) { e = xmlXPathCompile(BAD_CAST "count(i)"); s = xsltEvalXPathString(c, e); printf("again %d: [%s]\n", depth, t_s(s)); if (s) xmlFree(s); xmlXPathFreeCompExpr(e); }
    show("attributes", xmlXPathEval(BAD_CAST "i/@id", x));
    { xmlXPathObjectPtr o = xmlXPathEval(BAD_CAST "i/@id", x); if (o) valuePush(p, o); else valuePush(p, xmlXPathNewCString("none")); }
}
int main(void) {
    xmlDocPtr in, res; xsltStylesheetPtr st; xsltTransformContextPtr c;
    t_init(); xsltSetGenericErrorFunc(NULL, err); xmlSetGenericErrorFunc(NULL, t_quiet);
    xsltRegisterExtModuleElement(BAD_CAST "eval", BAD_CAST "urn:e", NULL, el_eval); xsltRegisterExtModuleElement(BAD_CAST "direct", BAD_CAST "urn:e", NULL, el_direct); xsltRegisterExtModuleElement(BAD_CAST "params", BAD_CAST "urn:e", NULL, el_params);
    xsltRegisterExtModuleFunction(BAD_CAST "f", BAD_CAST "urn:e", fn_f3);
    in = t_doc("<!DOCTYPE r [<!NOTATION gif SYSTEM 'g'><!ENTITY pic SYSTEM 'pic.gif' NDATA gif>]><r><i id='1'>one</i><i id='2'>two</i></r>", "in.xml");
    st = t_style("<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' xmlns:h='urn:h' extension-element-prefixes='e'>"
        "<xsl:strip-space elements='r'/><xsl:key name='k' match='i' use='@id'/><xsl:key name='e:k' match='i' use='\"x\"'/><xsl:decimal-format name='de' decimal-separator=',' grouping-separator='.'/>"
        "<e:data>own data</e:data><xsl:variable name='g' select='/r/i'/><xsl:variable name='gt'><z>global</z></xsl:variable>"
        "<xsl:template match='r'><o><xsl:variable name='v' select='\"local\"'/><xsl:variable name='n' select='i[2]'/><xsl:variable name='t'><b>tree</b>x</xsl:variable><xsl:variable name='e:q' select='5'/>"
        "<xsl:for-each select='.'><e:eval/><e:direct/><e:params/></xsl:for-each><xsl:if test='@bad'><e:eval bad='1'/></xsl:if>"
        "<v><xsl:value-of select='h:mine(4)'/>|<xsl:value-of select='generate-id()'/>|<xsl:value-of select='document(\"\")/*/e:data'/></v></o></xsl:template>"
        "<xsl:template match='i'><xsl:param name='p' select='\"none\"'/><xsl:param name='e:q' select='/..'/><i p='{$p}' q='{name($e:q)}'/></xsl:template></xsl:stylesheet>");
    xsltRegisterExtModuleFunction(BAD_CAST "inside", BAD_CAST "urn:e", fn_inside);
    if (!in || !st) { printf("no setup\n"); return 1; }
    c = xsltNewTransformContext(st, in);
    xmlXPathRegisterFuncNS(c->xpathCtxt, BAD_CAST "mine", BAD_CAST "urn:h", fn_mine); xmlXPathRegisterFunc(c->xpathCtxt, BAD_CAST "document", fn_doc); xmlXPathRegisterFunc(c->xpathCtxt, BAD_CAST "generate-id", fn_id);
    res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); t_show("functions of the host", res, st); if (res) xmlFreeDoc(res); xsltFreeTransformContext(c);
    xmlNewProp(xmlDocGetRootElement(in), BAD_CAST "bad", BAD_CAST "1");
    c = xsltNewTransformContext(st, in); xmlXPathRegisterFuncNS(c->xpathCtxt, BAD_CAST "mine", BAD_CAST "urn:h", fn_mine);
    res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); t_show("errors", res, st); if (res) xmlFreeDoc(res); xsltFreeTransformContext(c);
    xsltFreeStylesheet(st); xmlFreeDoc(in);
    in = t_doc("<r><i id='1'>one</i><i id='2'>two</i></r>", "in.xml");
    st = t_style("<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' xmlns:h='urn:h'><xsl:key name='k' match='i' use='@id'/><e:data>own data</e:data>"
        "<xsl:template match='r'><xsl:variable name='v' select='\"local\"'/><xsl:variable name='n' select='i[2]'/><xsl:variable name='t'><b>tree</b>x</xsl:variable><o><w>text</w><xsl:for-each select='e:inside()'><v n='{name()}'><xsl:value-of select='.'/></v></xsl:for-each></o></xsl:template></xsl:stylesheet>");
    c = xsltNewTransformContext(st, in); xmlXPathRegisterFuncNS(c->xpathCtxt, BAD_CAST "mine", BAD_CAST "urn:h", fn_mine);
    res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); t_show("inside a function", res, st); if (res) xmlFreeDoc(res); xsltFreeTransformContext(c);
    xsltFreeStylesheet(st); xmlFreeDoc(in);
    return t_done();
}
