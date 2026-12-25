/* math:random() goes on from one transform to the next: a server that builds two pages in one second gets different numbers. */
#include <libexslt/exslt.h>
#include "t.h"
#define RUNS 6
int main(void) {
    xmlChar *out[RUNS] = {0}; xmlDocPtr in; xsltStylesheetPtr st; int i, k, len, same = 0;
    t_init(); exsltRegisterAll();
    in = t_doc("<r/>", "in.xml");
    st = t_style("<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:m='http://exslt.org/math'><xsl:output method='text'/>"
        "<xsl:template match='/'><xsl:value-of select='concat(m:random(), \" \", m:random(), \" \", m:random(), \" \", m:random())'/></xsl:template></xsl:stylesheet>");
    for (i = 0; i < RUNS; i++) {
        xmlDocPtr res = xsltApplyStylesheet(st, in, NULL);
        if (!res || xsltSaveResultToString(&out[i], &len, res, st) || !out[i]) { printf("no result\n"); return 1; }
        xmlFreeDoc(res);
        for (k = 0; k < i; k++) same += !strcmp((char *)out[k], (char *)out[i]);
    }
    printf("%d runs, equal pairs: %d\n", RUNS, same);
    for (i = 0; i < RUNS; i++) xmlFree(out[i]);
    xsltFreeStylesheet(st); xmlFreeDoc(in);
    return t_done();
}
