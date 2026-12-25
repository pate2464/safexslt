/* What extension elements and functions call while a transform runs: text, templates, namespaces, parameters. */
#include "t.h"
static void err(void *c, const char *m, ...) { va_list a; (void)c; va_start(a, m); printf("err: "); vprintf(m, a); va_end(a); }
static int bad(xmlNodePtr i) { return xmlHasProp(i, BAD_CAST "bad") != NULL; } /* the parts that report an error, which costs the result */
static xmlNodePtr elem(xmlNodePtr n) { for (n = n ? n->children : NULL; n && n->type != XML_ELEMENT_NODE; n = n->next); return n; }
static void take(const char *label, xmlChar *s) { printf("%s: [%s]\n", label, t_s(s)); if (s) xmlFree(s); }
static void el_text(xsltTransformContextPtr c, xmlNodePtr n, xmlNodePtr i, xsltElemPreCompPtr p) {
    xmlNodePtr a, b, d; (void)n; (void)i; (void)p;
    a = xsltCopyTextString(c, c->insert, BAD_CAST "one <&", 0); b = xsltCopyTextString(c, c->insert, BAD_CAST " two", 0);
    d = xsltCopyTextString(c, c->insert, BAD_CAST "<raw/>", 1);
    printf("text: same=%d other=%d null=%d content=%s\n", a == b, a != d, xsltCopyTextString(c, c->insert, NULL, 0) == NULL, a ? t_s(a->content) : "none");
}
static void el_string(xsltTransformContextPtr c, xmlNodePtr n, xmlNodePtr i, xsltElemPreCompPtr p) {
    (void)p; take("string", xsltEvalTemplateString(c, n, i)); take("no body", xsltEvalTemplateString(c, n, elem(i)));
    printf("null: %d %d %d\n", !xsltEvalTemplateString(NULL, n, i), !xsltEvalTemplateString(c, NULL, i), !xsltEvalTemplateString(c, n, NULL));
}
static void el_avt(xsltTransformContextPtr c, xmlNodePtr n, xmlNodePtr i, xsltElemPreCompPtr p) {
    static const char *t[] = {"", "plain", "a{1+1}b", "{{x}}", "{name()}-{@id}", "{$v}", "{'}'}", "{q:x}", "open {1", "close } it"}; int k; (void)n; (void)p;
    for (k = bad(i) ? 8 : 0; k < (bad(i) ? 10 : 8); k++) { char l[40]; sprintf(l, "avt %d", k); take(l, xsltAttrTemplateValueProcessNode(c, BAD_CAST t[k], i)); }
    take("avt without an element", xsltAttrTemplateValueProcess(c, BAD_CAST "{1 div 4}")); take("avt null", xsltAttrTemplateValueProcess(c, NULL));
}
static void el_msg(xsltTransformContextPtr c, xmlNodePtr n, xmlNodePtr i, xsltElemPreCompPtr p) { (void)p; xsltMessage(c, n, i); printf("state=%d\n", c->state); }
static void el_ns(xsltTransformContextPtr c, xmlNodePtr n, xmlNodePtr i, xsltElemPreCompPtr p) {
    xmlNodePtr w = xmlNewChild(c->insert, NULL, BAD_CAST "w", NULL), x = xmlNewChild(w, NULL, BAD_CAST "x", NULL); xmlNs mine; xmlNsPtr a, b; (void)n; (void)p;
    memset(&mine, 0, sizeof mine); mine.type = XML_LOCAL_NAMESPACE; mine.href = BAD_CAST "urn:m"; mine.prefix = BAD_CAST "m";
    a = xsltGetNamespace(c, i, &mine, w); b = xsltGetNamespace(c, i, &mine, x);
    printf("ns: %s %s same=%d\n", a ? t_s(a->prefix) : "none", a ? t_s(a->href) : "none", a == b); xmlSetNs(w, a);
    mine.href = BAD_CAST "urn:other"; b = xsltGetPlainNamespace(c, i, &mine, w); printf("taken: %s %s\n", b ? t_s(b->prefix) : "none", b ? t_s(b->href) : "none"); xmlSetNs(x, b);
    b = xsltGetSpecialNamespace(c, i, BAD_CAST "urn:d", NULL, x); printf("default: %s %s\n", b ? t_s(b->prefix) : "none", b ? t_s(b->href) : "none");
    b = xsltGetSpecialNamespace(c, i, BAD_CAST "http://www.w3.org/XML/1998/namespace", BAD_CAST "xml", x); printf("xml: %s\n", b ? t_s(b->href) : "none");
    b = xsltGetSpecialNamespace(c, i, NULL, NULL, w); printf("none: %d\n", b == NULL);
    if (bad(i)) { b = xsltGetSpecialNamespace(c, i, NULL, NULL, x); printf("none: %d\n", b == NULL); }
    printf("null: %d %d\n", !xsltGetNamespace(c, i, NULL, w), !xsltGetSpecialNamespace(NULL, i, BAD_CAST "u", NULL, w));
}
static void eval(xsltTransformContextPtr c, const char *e, xmlNodePtr i) {
    xmlXPathCompExprPtr p = xmlXPathCompile(BAD_CAST e); xmlNsPtr *l = xmlGetNsList(i->doc, i); int n = 0; xmlChar *s; while (l && l[n]) n++;
    s = xsltEvalXPathStringNs(c, p, n, l); printf("eval %s: [%s] predicate=%d state=%d\n", e, t_s(s), xsltEvalXPathPredicate(c, p, l, n), c->state);
    if (s) xmlFree(s); if (l) xmlFree(l); xmlXPathFreeCompExpr(p);
}
static void el_eval(xsltTransformContextPtr c, xmlNodePtr n, xmlNodePtr i, xsltElemPreCompPtr p) {
    static const char *t[] = {"$v", "$g", "name()", "i[2]", "count(i)", "'x'", "e:look()", "concat(name(..), position(), last())", "key('k', '2')", "document('')/*/@version", "string($t)", "1 = 2", "name(current())"}; int k; (void)p;
    printf("node: %s same=%d inst=%s\n", c->node ? t_s(c->node->name) : "none", c->node == n, c->inst ? t_s(c->inst->name) : "none");
    for (k = 0; k < 13; k++) eval(c, t[k], i);
}
static void fn_node(xmlXPathParserContextPtr p, int nargs) {
    xsltTransformContextPtr c = xsltXPathGetTransformContext(p); (void)nargs;
    printf("in a function: node=%s xpath node=%s inst=%s\n", c->node ? t_s(c->node->name) : "none", p->context->node ? t_s(p->context->node->name) : "none", c->inst ? t_s(c->inst->name) : "none");
    valuePush(p, xmlXPathNewCString("n"));
}
static void fn_look(xmlXPathParserContextPtr p, int nargs) {
    xmlXPathContextPtr x = p->context; (void)nargs;
    printf("lookup: %d %d %d\n", xsltXPathFunctionLookup(x, BAD_CAST "look", BAD_CAST "urn:e") == fn_look, xsltXPathFunctionLookup(x, BAD_CAST "none", BAD_CAST "urn:e") == NULL,
        xsltXPathFunctionLookup(x, BAD_CAST "look", NULL) == NULL);
    valuePush(p, xmlXPathNewCString("ok"));
}
static void fn_stop(xmlXPathParserContextPtr p, int n) { (void)n; xsltXPathGetTransformContext(p)->state = XSLT_STATE_STOPPED; valuePush(p, xmlXPathNewCString("s")); }
int main(void) {
    xmlDocPtr in, res; xsltStylesheetPtr st;
    t_init(); xsltSetGenericErrorFunc(NULL, err); xmlSetGenericErrorFunc(NULL, t_quiet);
    xsltRegisterExtModuleElement(BAD_CAST "text", BAD_CAST "urn:e", NULL, el_text); xsltRegisterExtModuleElement(BAD_CAST "string", BAD_CAST "urn:e", NULL, el_string);
    xsltRegisterExtModuleElement(BAD_CAST "avt", BAD_CAST "urn:e", NULL, el_avt); xsltRegisterExtModuleElement(BAD_CAST "msg", BAD_CAST "urn:e", NULL, el_msg);
    xsltRegisterExtModuleElement(BAD_CAST "ns", BAD_CAST "urn:e", NULL, el_ns); xsltRegisterExtModuleElement(BAD_CAST "eval", BAD_CAST "urn:e", NULL, el_eval);
    xsltRegisterExtModuleFunction(BAD_CAST "node", BAD_CAST "urn:e", fn_node); xsltRegisterExtModuleFunction(BAD_CAST "look", BAD_CAST "urn:e", fn_look);
    xsltRegisterExtModuleFunction(BAD_CAST "stop", BAD_CAST "urn:e", fn_stop);
    xsltRegisterExtModuleFunction(BAD_CAST "node-set", BAD_CAST "urn:e", xsltFunctionNodeSet);
    in = t_doc("<r id='7'><i>1</i><i>2</i></r>", "in.xml");
    st = t_style("<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' xmlns:q='urn:q' extension-element-prefixes='e' exclude-result-prefixes='q'>"
        "<xsl:output omit-xml-declaration='yes' cdata-section-elements='cd'/><xsl:template match='r'><xsl:variable name='v' select='concat(@id, \"!\")'/><o>"
        "<t>pre<e:text/>post</t><cd>pre<e:text/>post</cd><s><e:string>x<xsl:value-of select='i[2]'/><b>bold</b><xsl:comment>no</xsl:comment><i/></e:string></s>"
        "<a><e:avt/></a><m><e:msg>say <xsl:value-of select='$v'/></e:msg><e:msg terminate='no'>two\n</e:msg></m><n><e:ns/></n>"
        "<f><xsl:value-of select='e:look()'/></f><xsl:variable name='t'><k>1</k><k>2</k></xsl:variable><c><xsl:value-of select='count(e:node-set($t)/k)'/>,<xsl:value-of select='count(e:node-set(i))'/></c>"
        "</o></xsl:template></xsl:stylesheet>");
    res = xsltApplyStylesheet(st, in, NULL); t_show("run", res, st); if (res) xmlFreeDoc(res);
    xsltFreeStylesheet(st);
    st = t_style("<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' extension-element-prefixes='e'><xsl:key name='k' match='i' use='.'/>"
        "<xsl:variable name='g' select='\"global\"'/><xsl:template match='r'><xsl:variable name='v' select='concat(@id, \"!\")'/><xsl:variable name='t'><k>5</k><k>6</k></xsl:variable><o><e:eval/>"
        "<xsl:for-each select='i'><xsl:sort select='.' order='descending'/><e:eval/><xsl:value-of select='e:node()'/><xsl:value-of select='/r/i[e:node() = \"n\"][1]'/></xsl:for-each></o></xsl:template></xsl:stylesheet>");
    res = xsltApplyStylesheet(st, in, NULL); t_show("eval", res, st); if (res) xmlFreeDoc(res);
    xsltFreeStylesheet(st);
    st = t_style("<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' extension-element-prefixes='e'><xsl:template match='/'>"
        "<o>before<e:msg terminate='yes'>the end</e:msg>after</o></xsl:template></xsl:stylesheet>");
    res = xsltApplyStylesheet(st, in, NULL); t_show("stopped", res, st); if (res) xmlFreeDoc(res);
    xsltFreeStylesheet(st);
    st = t_style("<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' extension-element-prefixes='e'><xsl:template match='r'>"
        "<o><e:avt bad='1'/><e:ns bad='1'/><e:msg terminate='maybe'>x</e:msg><e:string><e:none/>y</e:string></o></xsl:template></xsl:stylesheet>");
    res = xsltApplyStylesheet(st, in, NULL); t_show("errors", res, st); if (res) xmlFreeDoc(res);
    xsltFreeStylesheet(st);
    st = t_style("<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='urn:e' xmlns:m='urn:map'><m:e k='a'>Alpha</m:e><xsl:template match='r'>"
        "<o><xsl:value-of select='document(\"\")/*/m:e[@k=\"a\"]'/><xsl:if test='@stop'><xsl:value-of select='e:stop()'/><xsl:message>not reached</xsl:message></xsl:if></o></xsl:template></xsl:stylesheet>");
    res = xsltApplyStylesheet(st, in, NULL); t_show("own document", res, st); if (res) xmlFreeDoc(res);
    xmlNewProp(xmlDocGetRootElement(in), BAD_CAST "stop", BAD_CAST "1");
    res = xsltApplyStylesheet(st, in, NULL); t_show("stopped by a function", res, st); if (res) xmlFreeDoc(res);
    xsltFreeStylesheet(st); xmlFreeDoc(in);
    return t_done();
}
