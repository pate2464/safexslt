/* XPath functions written in C by the host: arguments, node-sets, results, errors. */
#include "t.h"
static void fn_add(xmlXPathParserContextPtr c, int n) {
    double a, b;
    if (n != 2) { xmlXPathSetArityError(c); return; }
    b = xmlXPathPopNumber(c); a = xmlXPathPopNumber(c); xmlXPathReturnNumber(c, a + b);
}
static void fn_upper(xmlXPathParserContextPtr c, int n) {
    xmlChar *s = xmlXPathPopString(c), *p; (void)n;
    for (p = s; p && *p; p++) if (*p >= 'a' && *p <= 'z') *p -= 32;
    xmlXPathReturnString(c, s);
}
static void fn_second(xmlXPathParserContextPtr c, int n) {
    xmlNodeSetPtr s = xmlXPathPopNodeSet(c), r = xmlXPathNodeSetCreate(NULL); (void)n;
    if (s && s->nodeNr > 1) xmlXPathNodeSetAdd(r, s->nodeTab[1]);
    xmlXPathFreeNodeSet(s); xmlXPathReturnNodeSet(c, r);
}
static void fn_ctx(xmlXPathParserContextPtr c, int n) {
    xsltTransformContextPtr t = xsltXPathGetTransformContext(c); char b[300]; (void)n;
    snprintf(b, sizeof b, "node=%s inst=%s uri=%s fn=%s size=%d pos=%d", t_s(c->context->node->name), t && t->inst ? t_s(t->inst->name) : "-",
        t_s(c->context->functionURI), t_s(c->context->function), c->context->contextSize, c->context->proximityPosition);
    xmlXPathReturnString(c, xmlStrdup(BAD_CAST b));
}
static void fn_fail(xmlXPathParserContextPtr c, int n) { (void)n; xmlXPathSetError(c, XPATH_INVALID_OPERAND); }
int main(void) {
    xsltStylesheetPtr st; xmlDocPtr in, res; xsltTransformContextPtr c; const xmlChar *u = BAD_CAST "urn:f"; int r;
    t_init(); xsltSetGenericErrorFunc(NULL, t_quiet); xmlSetGenericErrorFunc(NULL, t_quiet);
    printf("%d", xsltRegisterExtModuleFunction(BAD_CAST "add", u, fn_add));
    printf("%d", xsltRegisterExtModuleFunction(BAD_CAST "upper", u, fn_upper));
    printf("%d", xsltRegisterExtModuleFunction(BAD_CAST "second", u, fn_second));
    printf("%d", xsltRegisterExtModuleFunction(BAD_CAST "ctx", u, fn_ctx));
    printf("%d\n", xsltRegisterExtModuleFunction(BAD_CAST "fail", u, fn_fail));
    printf("lookup %d %d\n", xsltExtModuleFunctionLookup(BAD_CAST "add", u) == fn_add, xsltExtModuleFunctionLookup(BAD_CAST "no", u) == NULL);
    in = t_doc("<r><i>1a</i><i>2</i><i>3</i></r>", "in.xml");
    st = t_style(XSL("<xsl:template match='/' xmlns:f='urn:f'><o a='{f:add(2,f:add(1,.5))}' b='{f:upper(//i)}' av='{function-available(\"f:add\")},{function-available(\"f:zz\")}'><xsl:copy-of select='f:second(//i)'/><xsl:for-each select='//i'><c><xsl:value-of select='f:ctx()'/></c></xsl:for-each><p><xsl:value-of select='count(//i[f:add(.,0) > 1])'/></p></o></xsl:template>"));
    res = xsltApplyStylesheet(st, in, NULL); t_show("fn", res, st); xmlFreeDoc(res); xsltFreeStylesheet(st);
    st = t_style(XSL("<xsl:template match='/' xmlns:f='urn:f'><o><xsl:value-of select='f:fail()'/></o></xsl:template>"));
    res = xsltApplyStylesheet(st, in, NULL); t_show("fail", res, st); xmlFreeDoc(res); xsltFreeStylesheet(st);
    st = t_style(XSL("<xsl:template match='/' xmlns:l='urn:local'><o><xsl:value-of select='l:add(20,22)'/></o></xsl:template>"));
    c = xsltNewTransformContext(st, in); printf("local %d\n", xsltRegisterExtFunction(c, BAD_CAST "add", BAD_CAST "urn:local", fn_add));
    res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); t_show("local", res, st); xmlFreeDoc(res); xsltFreeTransformContext(c);
    r = xsltUnregisterExtModuleFunction(BAD_CAST "add", u); printf("unregister %d", r);
    r = xsltUnregisterExtModuleFunction(BAD_CAST "add", u); printf(" %d\n", r);
    xsltFreeStylesheet(st); xmlFreeDoc(in);
    return t_done();
}
