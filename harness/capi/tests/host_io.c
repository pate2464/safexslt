/* Files a host serves itself: libxml2 input callbacks for a scheme of its own, and its own entity loader. */
#include "t.h"
#include <libxml/xmlIO.h>
#include <libxml/parserInternals.h>
#define SHEET(body) "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform'>" body "</xsl:stylesheet>"
static const struct { const char *name, *text; } mem[] = {
    {"mem:inc.xsl", SHEET("<xsl:import href='mem:deep.xsl'/><xsl:template match='x'><inc/><xsl:apply-imports/></xsl:template>")},
    {"mem:deep.xsl", SHEET("<xsl:template match='x'><deep/></xsl:template>")},
    {"mem:bad.xsl", "<oops"},
    {"mem:doc.xml", "<!DOCTYPE d SYSTEM 'mem:d.dtd' [<!ENTITY e SYSTEM 'mem:e.txt'>]><d><x>&e;</x></d>"},
    {"mem:d.dtd", "<!ATTLIST d a CDATA 'from the dtd'>"}, {"mem:e.txt", "entity text"},
    {"mem:latin.xml", "<?xml version='1.0' encoding='iso-8859-1'?><l>caf\xe9</l>"},
    {"plain.xml", "<p>from the callback</p>"}, {NULL, NULL}};
typedef struct { const char *p; size_t left; } src;
static int plain = 0, quiet_open = 0, open_now = 0;
static int find(const char *n) { int i; for (i = 0; mem[i].name; i++) if (!strcmp(mem[i].name, n)) return i; return -1; }
static int m_match(const char *n) { return !strncmp(n, "mem:", 4) || (plain && !strcmp(n, "plain.xml")); }
static void *m_open(const char *n) {
    int i = find(n); src *s; if (!quiet_open) printf("  open %s%s\n", n, i < 0 ? ": none" : ""); if (i < 0) return NULL;
    s = malloc(sizeof *s); s->p = mem[i].text; s->left = strlen(s->p); open_now++; return s;
}
/* A few bytes at a time, as a slow source would. */
static int m_read(void *c, char *b, int len) { src *s = c; int n = s->left < 7 ? (int)s->left : 7; if (n > len) n = len; memcpy(b, s->p, n); s->p += n; s->left -= n; return n; }
static int m_close(void *c) { free(c); open_now--; return 0; }
/* Only what comes from loading; errors of the parser itself are another subject. */
static void on_error(void *u, xmlErrorPtr e) { (void)u; if (e->domain == XML_FROM_IO) printf("  error domain %d code %d level %d: %s", e->domain, e->code, e->level, e->message ? e->message : "(none)\n"); }
static xmlExternalEntityLoader old_loader; static int mode = 0;
static xmlParserInputPtr loader(const char *url, const char *id, xmlParserCtxtPtr ctxt) {
    printf("  loader %s id %s ctxt %d\n", t_s(BAD_CAST url), t_s(BAD_CAST id), ctxt != NULL);
    if (mode == 1) return NULL;
    if (mode == 2) { xmlParserInputPtr in = xmlNewStringInputStream(ctxt, BAD_CAST "<s>a string</s>"); if (in) in->filename = (char *)xmlStrdup(BAD_CAST "string.xml"); return in; }
    return old_loader(url, id, ctxt);
}
static void run(const char *label, const char *sheet, const char *input) {
    xmlDocPtr d, res; xsltStylesheetPtr st; printf("-- %s\n", label); st = t_style(sheet);
    if (!st) { printf("no stylesheet\n"); return; }
    d = t_doc(input, "in.xml"); res = xsltApplyStylesheet(st, d, NULL); t_show("result", res, st);
    if (res) xmlFreeDoc(res); xmlFreeDoc(d); xsltFreeStylesheet(st);
}
#define DOC(uri) SHEET("<xsl:template match='/'><o><xsl:copy-of select=\"document('" uri "')\"/></o></xsl:template>")
int main(void) {
    xsltStylesheetPtr st;
    t_init(); xmlSetStructuredErrorFunc(NULL, on_error); xsltSetGenericErrorFunc(NULL, t_quiet);
    t_put("plain.xml", "<p>from the disk</p>");
    xmlRegisterDefaultInputCallbacks(); xmlRegisterInputCallbacks(m_match, m_open, m_read, m_close);
    run("include", SHEET("<xsl:include href='mem:inc.xsl'/><xsl:template match='/'><o><xsl:apply-templates select='//x'/></o></xsl:template>"), "<r><x/></r>");
    run("include, missing", SHEET("<xsl:include href='mem:none.xsl'/>"), "<r/>"); run("import, broken", SHEET("<xsl:import href='mem:bad.xsl'/>"), "<r/>");
    run("document", DOC("mem:doc.xml"), "<r/>"); run("document, other encoding", DOC("mem:latin.xml"), "<r/>"); run("document, missing", DOC("mem:none.xml"), "<r/>");
    run("document, no such file", DOC("nowhere.xml"), "<r/>"); run("document, from disk", DOC("plain.xml"), "<r/>");
    plain = 1; run("document, callback before the disk", DOC("plain.xml"), "<r/>"); plain = 0;
    st = xsltParseStylesheetFile(BAD_CAST "mem:inc.xsl"); printf("stylesheet file: %d\n", st != NULL); if (st) xsltFreeStylesheet(st);
    old_loader = xmlGetExternalEntityLoader(); xmlSetExternalEntityLoader(loader); quiet_open = 1;
    run("loader passes on", DOC("mem:doc.xml"), "<r/>"); run("loader passes on, include", SHEET("<xsl:include href='mem:inc.xsl'/><xsl:template match='/'><o/></xsl:template>"), "<r/>");
    mode = 1; run("loader refuses a file that exists", DOC("plain.xml"), "<r/>"); run("loader refuses an include", SHEET("<xsl:include href='mem:inc.xsl'/>"), "<r/>");
    mode = 2; run("loader answers a string", DOC("plain.xml"), "<r/>");
    xmlSetExternalEntityLoader(old_loader); xmlCleanupInputCallbacks(); xmlSetStructuredErrorFunc(NULL, NULL); printf("still open: %d\n", open_now);
    return t_done();
}
