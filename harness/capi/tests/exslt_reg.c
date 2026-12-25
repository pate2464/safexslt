/* Which EXSLT modules a stylesheet can use after a program registered exactly ONE of them (or none). The argument names
 * the module; every run then asks for all nine, so a module that works without having been registered shows as well. */
#include "t.h"
#include <libxslt/xsltutils.h>
#include <libexslt/exslt.h>

typedef struct {
    const char *key;
    void (*reg)(void);
    const char *functions; /* every function the module registers, in the order of its exslt*Register */
    const char *element;   /* an instruction it registers, or NULL */
    const char *expr;      /* one call with a fixed answer */
} module;

static const module modules[] = {
    {"common", exsltCommonRegister, "node-set object-type", "document", "count(common:node-set($v)/q)"},
    {"crypto", exsltCryptoRegister, "md4 md5 sha1 rc4_encrypt rc4_decrypt", NULL, "crypto:md5('abc')"},
    {"math", exsltMathRegister, "min max highest lowest constant random abs sqrt power log sin cos tan asin acos atan atan2 exp", NULL,
     "math:max(//i)"},
    {"sets", exsltSetsRegister, "difference intersection distinct has-same-node leading trailing", NULL, "count(sets:distinct(//i))"},
    {"func", exsltFuncRegister, "", "result", "u:sq(7)"},
    {"str", exsltStrRegister, "tokenize split encode-uri decode-uri padding align concat replace", NULL, "count(str:tokenize('a,b,c', ','))"},
    {"date", exsltDateRegister,
     "add add-duration date date-time day-abbreviation day-in-month day-in-week day-in-year day-name day-of-week-in-month difference "
     "duration hour-in-day leap-year minute-in-hour month-abbreviation month-in-year month-name second-in-minute seconds sum time "
     "week-in-month week-in-year year", NULL, "date:year('2024-01-31')"},
    {"saxon", exsltSaxonRegister, "expression eval evaluate line-number systemId", NULL, "saxon:evaluate('1+2')"},
    {"dyn", exsltDynRegister, "evaluate map", NULL, "dyn:evaluate('1+2')"},
};
#define COUNT ((int)(sizeof modules / sizeof *modules))

/* Runs a text stylesheet with `body` as its only template and prints what it wrote, or only that it failed: what is left
 * in the result after an error is not what this test is about. */
static void ask(const char *label, const char *top, const char *body) {
    static char sheet[8192];
    xsltStylesheetPtr st; xsltTransformContextPtr c; xmlDocPtr in, res; xmlChar *out = NULL; int len = 0;
    snprintf(sheet, sizeof sheet, "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:u='urn:u'"
        " xmlns:common='http://exslt.org/common' xmlns:crypto='http://exslt.org/crypto' xmlns:math='http://exslt.org/math'"
        " xmlns:sets='http://exslt.org/sets' xmlns:func='http://exslt.org/functions' xmlns:str='http://exslt.org/strings'"
        " xmlns:date='http://exslt.org/dates-and-times' xmlns:saxon='http://icl.com/saxon' xmlns:dyn='http://exslt.org/dynamic'"
        " extension-element-prefixes='func'><xsl:output method='text'/>%s<xsl:template match='/'>"
        "<xsl:variable name='v'><q>1</q><q>2</q></xsl:variable>%s</xsl:template></xsl:stylesheet>", top, body);
    st = t_style(sheet);
    if (!st) { printf("%s: no stylesheet\n", label); return; }
    in = t_doc("<r><i>3</i><i>10</i><i>3</i></r>", "in.xml"); c = xsltNewTransformContext(st, in);
    res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c);
    if (!res || c->state != XSLT_STATE_OK) printf("%s: error\n", label);
    else { xsltSaveResultToString(&out, &len, res, st); printf("%s: %s\n", label, out ? t_s(out) : ""); }
    if (out) xmlFree(out);
    if (res) xmlFreeDoc(res);
    xsltFreeTransformContext(c); xmlFreeDoc(in); xsltFreeStylesheet(st);
}

static void probe(const module *m) {
    char label[64], body[6144], names[512], *n;
    size_t at = 0;
    body[0] = 0; strcpy(names, m->functions);
    for (n = strtok(names, " "); n; n = strtok(NULL, " "))
        at += snprintf(body + at, sizeof body - at, "<xsl:if test=\"function-available('%s:%s')\">%s </xsl:if>", m->key, n, n);
    if (m->element)
        snprintf(body + at, sizeof body - at, "<xsl:if test=\"element-available('%s:%s')\">[%s]</xsl:if>", m->key, m->element, m->element);
    snprintf(label, sizeof label, "%s available", m->key); ask(label, "", body);
    snprintf(body, sizeof body, "<xsl:value-of select=\"%s\"/>", m->expr);
    snprintf(label, sizeof label, "%s call", m->key);
    ask(label, strcmp(m->key, "func") ? "" : "<func:function name='u:sq'><xsl:param name='n'/><func:result select='$n * $n'/></func:function>", body);
}

int main(int argc, char **argv) {
    const char *want = argc > 1 ? argv[1] : "";
    int i, known = !strcmp(want, "none");
    t_init();
    for (i = 0; i < COUNT; i++)
        if (!strcmp(want, modules[i].key)) { modules[i].reg(); known = 1; }
    if (!known) { printf("usage: exslt_reg none|<module>\n"); return 2; }
    for (i = 0; i < COUNT; i++) probe(&modules[i]);
    return t_done();
}
