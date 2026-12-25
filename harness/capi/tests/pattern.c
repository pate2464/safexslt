/* Match patterns and number formatting, called from outside a transformation. */
#include "t.h"
#include <libxslt/pattern.h>
#include <libxslt/numbersInternals.h>
int main(void) {
    const char *p[] = {"/", "a", "a/b", "a//c", "b[2]", "@x", "text()", "a|c", "b[last()]/c", "*"};
    xmlDocPtr d; xmlNodePtr n, r; xsltStylesheetPtr st; xsltTransformContextPtr c; xmlChar *o = NULL; int i;
    t_init(); xsltSetGenericErrorFunc(NULL, t_quiet);
    d = t_doc("<a x='1'><b><c>t</c></b></a>", "in.xml"); r = xmlDocGetRootElement(d); st = t_style(XSL("<xsl:template match='/'/>")); c = xsltNewTransformContext(st, d);
    for (i = 0; i < 10; i++) {
        xsltCompMatchPtr m = xsltCompilePattern(BAD_CAST p[i], d, r, st, c);
        printf("%-12s", p[i]); if (!m) { printf(" no pattern\n"); continue; }
        printf(" /=%d", xsltTestCompMatchList(c, (xmlNodePtr)d, m));
        for (n = r; n; n = n->type == XML_ELEMENT_NODE ? n->children : NULL) printf(" %s=%d", t_s(n->name), xsltTestCompMatchList(c, n, m));
        printf(" @x=%d\n", xsltTestCompMatchList(c, (xmlNodePtr)r->properties, m)); xsltFreeCompMatchList(m);
    }
    printf("bad %d\n", xsltCompilePattern(BAD_CAST "a[", d, r, st, c) == NULL);
    i = xsltFormatNumberConversion(st->decimalFormat, BAD_CAST "#,##0.00;(#)", -1234.567, &o); printf("fmt %d %s\n", i, t_s(o)); if (o) xmlFree(o);
    xsltFreeTransformContext(c); xsltFreeStylesheet(st); xmlFreeDoc(d);
    return t_done();
}
