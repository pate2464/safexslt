/* The call sequence language bindings use: a COPY of the stylesheet document, _private fields, a context per run. */
#include "t.h"
int main(void) {
    const char *p[] = {"who", "\"binding\"", NULL}; xmlDocPtr sd, copy, in, res; xsltStylesheetPtr st; xsltTransformContextPtr c; xmlChar *s; int n, i;
    t_init(); xsltSetGenericErrorFunc(NULL, t_quiet);
    sd = t_doc(XSL("<xsl:key name='k' match='i' use='.'/><xsl:param name='who'/><xsl:template match='/'><o><xsl:value-of select='$who'/>:<xsl:value-of select='count(key(\"k\",\"1\"))'/></o></xsl:template>"), "s.xsl");
    copy = xmlCopyDoc(sd, 1); st = xsltParseStylesheetDoc(copy); st->_private = &n; in = t_doc("<r><i>1</i><i>1</i></r>", NULL);
    for (i = 0; i < 2; i++) {
        c = xsltNewTransformContext(st, in); c->_private = st; c->xinclude = 1;
        res = xsltApplyStylesheetUser(st, in, p, NULL, NULL, c); printf("ctx private %d\n", c->_private == st); xsltFreeTransformContext(c);
        s = NULL; xsltSaveResultToString(&s, &n, res, st); printf("%d %s", n, t_s(s)); if (s) xmlFree(s);
        xmlFreeDoc(res);
    }
    printf("private kept %d\n", st->_private == &n); xmlFreeDoc(in); xsltFreeStylesheet(st); xmlFreeDoc(sd);
    return t_done();
}
