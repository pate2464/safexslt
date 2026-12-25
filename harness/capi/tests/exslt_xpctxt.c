/* EXSLT without XSLT: exslt<Module>XpathCtxtRegister puts one module's functions into a plain libxml2 XPath context, and
 * libxml2's own engine calls them. No stylesheet and no libxslt transform is involved. The argument names the module. */
#include "t.h"
#include <libexslt/exslt.h>

typedef struct {
    const char *key;
    int (*reg)(xmlXPathContextPtr, const xmlChar *);
    const char *exprs[32];
} module;

static const module modules[] = {
    {"math", exsltMathXpathCtxtRegister,
     {"p:max(//i)", "p:min(//i)", "count(p:highest(//i))", "count(p:lowest(//i))", "p:constant('PI', 5)", "p:abs(-2)", "p:sqrt(9)", "p:power(2, 10)",
      "p:log(1)", "p:sin(0)", "p:cos(0)", "p:tan(0)", "p:asin(0)", "p:acos(1)", "p:atan(0)", "p:atan2(0, 1)", "p:exp(0)", "p:random() <= 1"}},
    {"sets", exsltSetsXpathCtxtRegister,
     {"count(p:distinct(//i))", "count(p:difference(//i, //i[1]))", "string(p:intersection(//i, //i[2]))", "p:has-same-node(//i, //i[1])",
      "count(p:leading(//i, //i[3]))", "count(p:trailing(//i, //i[1]))"}},
    {"str", exsltStrXpathCtxtRegister,
     {"p:padding(5, 'ab')", "p:align('x', '-----', 'center')", "p:concat(//i)", "p:encode-uri('a b', true())", "p:decode-uri('a%20b')",
      "p:tokenize('a,b', ',')"}}, /* needs a transform, so the module leaves it out here */
    {"date", exsltDateXpathCtxtRegister,
     {"p:year('2024-01-31')", "p:month-in-year('2024-01-31')", "p:month-name('2024-01-31')", "p:month-abbreviation('2024-01-31')",
      "p:week-in-year('2024-01-31')", "p:week-in-month('2024-01-31')", "p:day-in-year('2024-01-31')", "p:day-in-month('2024-01-31')",
      "p:day-of-week-in-month('2024-01-31')", "p:day-in-week('2024-01-31')", "p:day-name('2024-01-31')", "p:day-abbreviation('2024-01-31')",
      "p:leap-year('2024-01-31')", "p:hour-in-day('10:20:30')", "p:minute-in-hour('10:20:30')", "p:second-in-minute('10:20:30')",
      "p:date('2024-01-31T10:20:30')", "p:time('2024-01-31T10:20:30')", "p:add('2024-01-31', 'P1M')", "p:add-duration('P1D', 'PT5H')",
      "p:difference('2024-01-31', '2024-02-02')", "p:duration(90)", "p:seconds('PT1M')", "p:sum(//d)", "string-length(p:date-time()) > 18"}},
};

static void eval(xmlXPathContextPtr c, const char *expr) {
    xmlXPathObjectPtr r = xmlXPathEval((const xmlChar *)expr, c);
    xmlChar *s = r ? xmlXPathCastToString(r) : NULL;
    if (r) printf("%s = type %d '%s'\n", expr, (int)r->type, t_s(s));
    else printf("%s = error\n", expr);
    if (s) xmlFree(s);
    xmlXPathFreeObject(r);
}

int main(int argc, char **argv) {
    const char *want = argc > 1 ? argv[1] : "";
    const module *m = NULL;
    xmlDocPtr d; xmlXPathContextPtr c; int i;
    for (i = 0; i < (int)(sizeof modules / sizeof *modules); i++)
        if (!strcmp(want, modules[i].key)) m = &modules[i];
    t_init();
    if (!m) { printf("usage: exslt_xpctxt <module>\n"); return 2; }
    d = t_doc("<r><i>3</i><i>10</i><i>3</i><d>P1D</d><d>PT12H</d></r>", "in.xml"); c = xmlXPathNewContext(d);
    printf("no context: %d\n", m->reg(NULL, (const xmlChar *)"p"));
    printf("no prefix: %d\n", m->reg(c, NULL));
    eval(c, m->exprs[0]); /* not registered yet */
    printf("registered: %d\n", m->reg(c, (const xmlChar *)"p"));
    for (i = 0; m->exprs[i]; i++) eval(c, m->exprs[i]);
    xmlXPathFreeContext(c); xmlFreeDoc(d);
    return t_done();
}
