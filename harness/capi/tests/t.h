/* Shared helpers for the C API tests. Each test is ONE program, compiled once against the real libxslt and then run
 * with the real DLL and with ours next to it. Only stdout and the exit code are compared. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <libxml/parser.h>
#include <libxml/tree.h>
#include <libxml/xpath.h>
#include <libxml/xpathInternals.h>
#include <libxml/xmlerror.h>
#include <libxslt/xslt.h>
#include <libxslt/xsltInternals.h>
#include <libxslt/transform.h>
#include <libxslt/xsltutils.h>
#include <libxslt/extensions.h>
#include <libxslt/variables.h>
#include <libxslt/imports.h>
#include <libxslt/documents.h>
#include <libxslt/security.h>
#include <libxslt/namespaces.h>
#include <libxslt/templates.h>
#include <libxslt/extra.h>
#ifdef _WIN32
#include <io.h>
#include <fcntl.h>
#endif

static volatile long t_live = 0; /* blocks from libxml2's allocator that are still in use */
static void *t_malloc(size_t n) { void *p = malloc(n); if (p) t_live++; return p; }
static void t_free(void *p) { if (p) t_live--; free(p); }
static void *t_realloc(void *p, size_t n) { void *q = realloc(p, n); if (!p && q) t_live++; return q; }
static char *t_strdup(const char *s) { size_t n = strlen(s) + 1; char *p = t_malloc(n); if (p) memcpy(p, s, n); return p; }
static void t_quiet(void *c, const char *m, ...) { (void)c; (void)m; }

static void t_init(void) {
#ifdef _WIN32
    _setmode(_fileno(stdout), _O_BINARY);
#endif
    setvbuf(stdout, NULL, _IONBF, 0); /* keep what was printed before a crash */
    xmlMemSetup(t_free, t_malloc, t_realloc, t_strdup);
    xmlInitParser();
}
static int t_done(void) {
    xmlResetLastError();
    xsltCleanupGlobals();
    xmlCleanupParser();
    printf("live blocks: %ld\n", t_live); /* ours must be 0 or no higher than the real one */
    return 0;
}
static xmlDocPtr t_doc(const char *s, const char *url) {
    return xmlReadMemory(s, (int)strlen(s), url, NULL, XSLT_PARSE_OPTIONS);
}
#define XSL(body) "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform'>" body "</xsl:stylesheet>"
static xsltStylesheetPtr t_style(const char *s) {
    xmlDocPtr d = t_doc(s, "style.xsl");
    xsltStylesheetPtr st = d ? xsltParseStylesheetDoc(d) : NULL;
    if (d && !st) xmlFreeDoc(d); /* after a failure the document still belongs to the caller */
    return st;
}
static const char *t_s(const xmlChar *s) { return s ? (const char *)s : "(null)"; }
static void t_show(const char *label, xmlDocPtr res, xsltStylesheetPtr st) {
    xmlChar *out = NULL; int len = -7, rc;
    if (!res) { printf("%s: no result\n", label); return; }
    rc = xsltSaveResultToString(&out, &len, res, st);
    printf("%s: rc=%d len=%d\n%s\n", label, rc, len, t_s(out));
    if (out) xmlFree(out);
}
static void t_put(const char *f, const char *s) { FILE *h = fopen(f, "wb"); if (h) { fputs(s, h); fclose(h); } }
static void t_cat(const char *f) {
    FILE *h = fopen(f, "rb"); int c;
    if (!h) { printf("%s: missing\n", f); return; }
    printf("[%s]\n", f);
    while ((c = fgetc(h)) != EOF) putchar(c);
    fclose(h);
}
