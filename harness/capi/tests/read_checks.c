/* A program that forbids reading files or the network: which loads ask it, and what is reported to whom. */
#include "t.h"
#include <stdarg.h>
#include <libxslt/security.h>
#include <libxslt/documents.h>
#include <libxslt/imports.h>
static void say(const char *who, const char *fmt, va_list ap) { char b[2000]; vsnprintf(b, sizeof b, fmt, ap); printf("  %s: %s%s", who, b, *b && b[strlen(b) - 1] == '\n' ? "" : "|\n"); }
static void xml_generic(void *c, const char *f, ...) { va_list ap; (void)c; va_start(ap, f); say("libxml2", f, ap); va_end(ap); }
static void xslt_generic(void *c, const char *f, ...) { va_list ap; (void)c; va_start(ap, f); say("libxslt", f, ap); va_end(ap); }
static void own(void *c, const char *f, ...) { va_list ap; (void)c; va_start(ap, f); say("context", f, ap); va_end(ap); }
static int refuse_secret(xsltSecurityPrefsPtr s, xsltTransformContextPtr c, const char *v) {
    int ok = v == NULL || strstr(v, "secret") == NULL;
    (void)s; printf("  asked for %s, %s context: %s\n", v ? v : "(null)", c ? "with" : "no", ok ? "yes" : "no"); return ok;
}
static int refuse_net(xsltSecurityPrefsPtr s, xsltTransformContextPtr c, const char *v) { (void)s; printf("  asked for the network, %s context: %s\n", c ? "with" : "no", v ? v : "(null)"); return 0; }
static void put(const char *name, const char *text) { FILE *f = fopen(name, "wb"); if (f) { fputs(text, f); fclose(f); } }
#define XSL "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform'>"
static void run(const char *what, const char *body, int with_own) {
    char s[4000]; xsltStylesheetPtr st; xmlDocPtr in, res; xsltTransformContextPtr c;
    snprintf(s, sizeof s, "%s%s</xsl:stylesheet>", XSL, body);
    printf("-- %s\n", what);
    st = t_style(s); if (!st) { printf("  no stylesheet\n"); return; }
    printf("  stylesheet with %d errors\n", st->errors);
    in = t_doc("<r><i/></r>", "in.xml"); c = xsltNewTransformContext(st, in);
    if (with_own) xsltSetTransformErrorFunc(c, NULL, own);
    res = xsltApplyStylesheetUser(st, in, NULL, NULL, NULL, c);
    printf("  state %d result %d\n", c->state, res != NULL);
    if (res) xmlFreeDoc(res);
    xsltFreeTransformContext(c); xmlFreeDoc(in); xsltFreeStylesheet(st);
}
int main(void) {
    static const char *urls[] = {"secret.xml", "open.xml", "file:///tmp/secret.xml", "http://127.0.0.1:9/x.xml", "file:///tmp/a%20secret.xml#x", "://x", "1a://x", "file://%zz/x", NULL};
    char body[1000]; int i; xsltStylesheetPtr st; xsltSecurityPrefsPtr sec;
    t_init(); sec = xsltNewSecurityPrefs(); xmlSetGenericErrorFunc(NULL, xml_generic); xsltSetGenericErrorFunc(NULL, xslt_generic);
    put("secret.xml", "<s>secret</s>"); put("open.xml", "<s>open</s>");
    put("secret.xsl", XSL "<xsl:template match='/'>secret</xsl:template></xsl:stylesheet>"); put("open.xsl", XSL "<xsl:template match='/'>open</xsl:template></xsl:stylesheet>");
    put("outer.xsl", XSL "<xsl:include href='secret.xsl'/></xsl:stylesheet>");
    xsltSetSecurityPrefs(sec, XSLT_SECPREF_READ_FILE, refuse_secret); xsltSetSecurityPrefs(sec, XSLT_SECPREF_READ_NETWORK, refuse_net);
    xsltSetDefaultSecurityPrefs(sec);
    for (i = 0; urls[i]; i++) {
        snprintf(body, sizeof body, "<xsl:template match='/'><o><xsl:copy-of select=\"document('%s')\"/></o></xsl:template>", urls[i]);
        run(urls[i], body, i == 0);
        printf("  xsltCheckRead: %d\n", xsltCheckRead(sec, NULL, BAD_CAST urls[i]));
    }
    run("include refused", "<xsl:include href='secret.xsl'/>", 0); run("include allowed", "<xsl:include href='open.xsl'/>", 0);
    run("import refused", "<xsl:import href='secret.xsl'/>", 0); run("import allowed", "<xsl:import href='open.xsl'/>", 0);
    for (i = 0; i < 4; i++) {
        const char *name = i == 0 ? "secret.xsl" : i == 1 ? "open.xsl" : i == 2 ? "outer.xsl" : "missing.xsl";
        printf("-- xsltParseStylesheetFile %s\n", name); st = xsltParseStylesheetFile(BAD_CAST name);
        printf("  %s\n", !st ? "none" : st->errors ? "errors" : "ok"); if (st) xsltFreeStylesheet(st);
    }
    xsltSetDefaultSecurityPrefs(NULL); xsltFreeSecurityPrefs(sec);
    for (i = 0; i < 5; i++) { static const char *f[] = {"secret.xml", "open.xml", "secret.xsl", "open.xsl", "outer.xsl"}; remove(f[i]); }
    return t_done();
}
