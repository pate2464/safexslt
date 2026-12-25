/* Fields of xsltTransformContext, parse options, and the recursion limits a host can set. */
#include "t.h"
int main(void) {
    xsltStylesheetPtr st; xmlDocPtr in, res; xsltTransformContextPtr c; int old, mine = 5;
    t_init(); xsltSetGenericErrorFunc(NULL, t_quiet);
    st = t_style(XSL("<xsl:template match='/'><xsl:call-template name='r'><xsl:with-param name='d' select='50'/></xsl:call-template></xsl:template><xsl:template name='r'><xsl:param name='d'/><x><xsl:if test='$d > 0'><xsl:call-template name='r'><xsl:with-param name='d' select='$d - 1'/></xsl:call-template></xsl:if></x></xsl:template>"));
    in = t_doc("<r/>", "in.xml"); c = xsltNewTransformContext(st, in);
    printf("style=%d doc=%d xpath=%d dict=%d maxDepth=%d maxVars=%d parserOptions=%d\n", c->style == st, c->document && c->document->doc == in, c->xpathCtxt != NULL, c->dict != NULL, c->maxTemplateDepth, c->maxTemplateVars, c->parserOptions);
    old = xsltSetCtxtParseOptions(c, 2); printf("options old=%d now=%d\n", old, c->parserOptions); c->_private = &mine;
    res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); printf("state=%d private=%d\n", c->state, *(int *)c->_private); t_show("deep", res, st); xmlFreeDoc(res); xsltFreeTransformContext(c);
    c = xsltNewTransformContext(st, in); c->maxTemplateDepth = 20; res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c); printf("limited: state=%d res=%d\n", c->state, res != NULL); xmlFreeDoc(res); xsltFreeTransformContext(c);
    old = xsltMaxDepth; xsltMaxDepth = 10; res = xsltApplyStylesheet(st, in, NULL); printf("global limit: res=%d\n", res != NULL); xmlFreeDoc(res); xsltMaxDepth = old;
    xmlFreeDoc(in); xsltFreeStylesheet(st);
    return t_done();
}
