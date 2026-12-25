/* Which handler hears what when a file that the library loads is not good XML: an include, an import, a stylesheet file, document(). */
#include "t.h"
#include <stdarg.h>
static void say(const char *who, const char *fmt, va_list ap) { char b[2000]; vsnprintf(b, sizeof b, fmt, ap); printf("  %s: %s%s", who, b, *b && b[strlen(b) - 1] == '\n' ? "" : "|\n"); }
static void xml_generic(void *c, const char *f, ...) { va_list ap; (void)c; va_start(ap, f); say("libxml2", f, ap); va_end(ap); }
static void xslt_generic(void *c, const char *f, ...) { va_list ap; (void)c; va_start(ap, f); say("libxslt", f, ap); va_end(ap); }
static void structured(void *u, xmlErrorPtr e) {
    (void)u; printf("  structured: domain %d code %d level %d file %s line %d str1 %s str2 %s str3 %s int1 %d int2 %d: %s", e->domain, e->code, e->level, e->file ? e->file : "-", e->line, e->str1 ? e->str1 : "-", e->str2 ? e->str2 : "-", e->str3 ? e->str3 : "-", e->int1, e->int2, e->message ? e->message : "\n");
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
        printf("  last: %s\n", xmlGetLastError() ? xmlGetLastError()->message : "-\n"); xmlResetLastError();
    }
}
#define T(x) "<xsl:template match='/'>" x "</xsl:template>"
static const char *const BAD[] = {
    "<r>\n<a><b></r>", "", "text", "<r/>\n<r/>", "<r>\n  <a", "<r a=1/>", "<r>\n<a b='1' 2/></r>", "<r><?xml version='1.0'?></r>", "<r><?XML x?></r>",
    "<r>\n<p:a/></r>", "<r p:a='1'/>", "<r><?a:b c?></r>", "<r><a:/></r>", "<r><a:b:c/></r>", "<r xmlns:p='u'><p:a></p:b></r>", "<r><a></></r>", "<r>\xC3\xA9\xE2\x82\xAC<a></b></r>",
    "<r>\n<a>&nope;</a><b></r>", "<r a='1' a='2'/>", "<r>a & b</r>", "<r a='&#0;' b/>", "<r a='1'b='<'/>", "<r>&#x110000;</r>", "<r>\n<!-- a -- b --><!-- c", "<r>a ]]> b</r>", "<r><![CDATA[abc", "<r><?p x", "<r xmlns='foo'/>", "<r xmlns:p='a b' xmlns:p='c'/>", "<r xmlns:p='u:u' xmlns:q='u:u' p:a='1' q:a='2'/>", "<?xml version='1.0' encoding='bogus'?><r/>", "<?xml version='2.0'?><r/>", "<!DOCTYPE r x><r/>",
};
int main(void) {
    unsigned i; int how;
    t_init(); xmlSetGenericErrorFunc(NULL, xml_generic); xsltSetGenericErrorFunc(NULL, xslt_generic);
    t_put("open.xsl", HEAD "\n<xsl:template match='/'><a></b></xsl:template></xsl:stylesheet>"); t_put("warn.xsl", HEAD "\n<xsl:template match='/'><p:a/></xsl:template></xsl:stylesheet>");
    compile("include", "<xsl:include href='open.xsl'/>"); compile("import", "<xsl:import href='open.xsl'/>"); compile("include with an unknown prefix", "<xsl:include href='warn.xsl'/>");
    for (how = 0; how < 2; how++) {
        xsltStylesheetPtr st; xmlDocPtr in, res;
        printf("-- xsltParseStylesheetFile, %s\n", how ? "structured" : "generic"); if (how) xmlSetStructuredErrorFunc(NULL, structured);
        st = xsltParseStylesheetFile(BAD_CAST "open.xsl"); printf("  %s\n", st ? "ok" : "none"); if (st) xsltFreeStylesheet(st);
        st = t_style(HEAD T("<o><xsl:copy-of select=\"document('bad.xml')\"/></o>") "</xsl:stylesheet>"); in = t_doc("<r/>", "in.xml");
        for (i = 0; i < sizeof BAD / sizeof *BAD; i++) {
            t_put("bad.xml", BAD[i]); printf("-- document %u, %s\n", i, how ? "structured" : "generic"); res = xsltApplyStylesheet(st, in, NULL);
            t_show("result", res, st); if (res) xmlFreeDoc(res);
        }
        xmlFreeDoc(in); xsltFreeStylesheet(st); xmlSetStructuredErrorFunc(NULL, NULL);
    }
    remove("open.xsl"); remove("warn.xsl"); remove("bad.xml");
    return t_done();
}
