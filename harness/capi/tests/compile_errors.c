/* Which handler hears what when a stylesheet has errors, and in which order. */
#include "t.h"
#include <stdarg.h>
static void say(const char *who, const char *fmt, va_list ap) { char b[2000]; vsnprintf(b, sizeof b, fmt, ap); printf("  %s: %s%s", who, b, *b && b[strlen(b) - 1] == '\n' ? "" : "\n"); }
static void xml_generic(void *c, const char *f, ...) { va_list ap; (void)c; va_start(ap, f); say("libxml2", f, ap); va_end(ap); }
static void xslt_generic(void *c, const char *f, ...) { va_list ap; (void)c; va_start(ap, f); say("libxslt", f, ap); va_end(ap); }
static void structured(void *u, xmlErrorPtr e) {
    int inside = e->str1 && e->int1 < (int)strlen(e->str1) && e->int1 < 100; /* the cases where the default output shows the expression */
    (void)u; printf("  structured: domain %d code %d level %d file %s line %d str1 %s int1 %d: %s", e->domain, e->code, e->level, e->file ? e->file : "-", e->line, inside ? e->str1 : "-", inside ? e->int1 : -1, e->message ? e->message : "\n");
}
#define HEAD "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform'>"
static void compile(const char *what, const char *body) {
    char s[4000]; int how;
    snprintf(s, sizeof s, "%s%s</xsl:stylesheet>", HEAD, body);
    for (how = 0; how < 2; how++) {
        xmlDocPtr d; xsltStylesheetPtr st;
        printf("-- %s, %s\n", what, how ? "structured" : "generic");
        d = t_doc(s, "style.xsl"); if (how) xmlSetStructuredErrorFunc(NULL, structured);
        st = xsltParseStylesheetDoc(d); xmlSetStructuredErrorFunc(NULL, NULL);
        if (st) { printf("  %d errors\n", st->errors); xsltFreeStylesheet(st); } else { printf("  no stylesheet\n"); xmlFreeDoc(d); }
    }
}
#define T(x) "<xsl:template match='/'>" x "</xsl:template>"
int main(void) {
    char body[1000], pad[130]; int how;
    t_init(); xmlSetGenericErrorFunc(NULL, xml_generic); xsltSetGenericErrorFunc(NULL, xslt_generic);
    compile("select", T("<xsl:value-of select='1 +'/>")); compile("test", T("<xsl:if test='a b'/>")); compile("attribute", T("<a b='{1+}'/>"));
    compile("two", T("<xsl:value-of select='1 +'/><xsl:value-of select=')'/>")); compile("key", "<xsl:key name='k' match='a' use='1 +'/>");
    compile("match", "<xsl:template match='a[1'/>"); compile("global", "<xsl:variable name='v' select='$'/>"); compile("quote", T("<xsl:value-of select='\"a'/>"));
    memset(pad, 'a', 110); pad[110] = 0; snprintf(body, sizeof body, T("<xsl:value-of select='%s +'/>"), pad); compile("long", body);
    snprintf(body, sizeof body, T("<xsl:value-of select='%s b c'/>"), pad); compile("long, inside", body);
    compile("sort", T("<xsl:for-each select='a'><xsl:sort select='1 +'/></xsl:for-each>")); compile("number", T("<xsl:number value='1 +'/>")); compile("param", T("<xsl:call-template name='x'><xsl:with-param name='p' select='1 +'/></xsl:call-template>"));
    compile("closing brace", T("<a b='x}y' c='{1}'/>")); compile("others", T("<xsl:copy-of select='1 +'/><xsl:choose><xsl:when test='('/></xsl:choose><xsl:apply-templates select='1 +'/>") "<xsl:key name='k' match='a[' use='1'/>");
    compile("names", T("<xsl:element name='{'/><xsl:attribute name='a{1+}'/><xsl:call-template/><xsl:variable/>")); compile("warnings", T("<xsl:apply-templates><xsl:sort select='v' data-type='bogus'/></xsl:apply-templates>")); compile("no error", T("<a/>"));
    compile("many", T("<xsl:for-each select='('><xsl:value-of select='//'/></xsl:for-each><b c='{'/><xsl:number count='a['/>"));
    { /* a warning is reported by the parse, not by every run */
        xmlDocPtr in = t_doc("<r/>", "in.xml"), res; xsltStylesheetPtr st = t_style(HEAD T("<o><xsl:apply-templates><xsl:sort select='v' data-type='bogus'/></xsl:apply-templates></o>") "</xsl:stylesheet>");
        for (how = 0; how < 2; how++) { printf("run %d\n", how); res = xsltApplyStylesheet(st, in, NULL); t_show("result", res, st); xmlFreeDoc(res); }
        xmlFreeDoc(in); xsltFreeStylesheet(st);
    }
    return t_done();
}
