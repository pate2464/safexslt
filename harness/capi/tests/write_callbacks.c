/* Result documents that a host stores itself: libxml2 output callbacks for a scheme of its own. */
#include "t.h"
#include <stdarg.h>
#include <libxml/xmlIO.h>
#include <libxslt/security.h>
#include <libexslt/exslt.h>
#define SHEET(body) "<xsl:stylesheet version='1.1' xmlns:xsl='http://www.w3.org/1999/XSL/Transform' xmlns:e='http://exslt.org/common' xmlns:s='http://icl.com/saxon'" \
    " xmlns:r='org.apache.xalan.xslt.extensions.Redirect' extension-element-prefixes='e s r' exclude-result-prefixes='e s r'>" body "</xsl:stylesheet>"
typedef struct { char name[100]; char text[20000]; int len, fail; } sink;
static int open_now = 0, disk = 0;
static int w_match(const char *n) { return !strncmp(n, "mem:", 4) || (disk && strstr(n, "disk.xml") != NULL); }
static void *w_open(const char *n) {
    sink *s; printf("  open %s\n", n); if (strstr(n, "refuse")) return NULL;
    s = calloc(1, sizeof *s); snprintf(s->name, sizeof s->name, "%s", n); s->fail = strstr(n, "full") != NULL; open_now++; return s;
}
static int w_write(void *c, const char *b, int len) { sink *s = c; if (s->fail) return -1; if (s->len + len < (int)sizeof s->text) { memcpy(s->text + s->len, b, len); s->len += len; } return len; }
static int w_close(void *c) {
    sink *s = c; int i; printf("  close %s: %d bytes: ", s->name, s->len);
    for (i = 0; i < s->len && i < 300; i++) { unsigned char ch = (unsigned char)s->text[i]; if (ch < 128) putchar(ch); else printf("\\x%02x", ch); }
    printf("\n"); i = strstr(s->name, "badclose") ? -1 : 0; free(s); open_now--; return i;
}
static void say(const char *who, const char *fmt, va_list ap) { char b[2000]; vsnprintf(b, sizeof b, fmt, ap); printf("  %s: %s%s", who, b, *b && b[strlen(b) - 1] == '\n' ? "" : "|\n"); }
static void xml_generic(void *c, const char *f, ...) { va_list ap; (void)c; va_start(ap, f); say("libxml2", f, ap); va_end(ap); }
static void xslt_generic(void *c, const char *f, ...) { va_list ap; (void)c; va_start(ap, f); say("libxslt", f, ap); va_end(ap); }
static void show_file(const char *n) { char b[500]; size_t k; FILE *f = fopen(n, "rb"); if (!f) { printf("  file %s: none\n", n); return; } k = fread(b, 1, sizeof b - 1, f); b[k] = 0; fclose(f); remove(n); printf("  file %s: %s\n", n, b); }
static void run(const char *label, const char *body) {
    char s[4000]; xmlDocPtr d, res; xsltStylesheetPtr st; xsltTransformContextPtr c; printf("-- %s\n", label);
    snprintf(s, sizeof s, SHEET("<xsl:template match='/'><o>%s<after/></o></xsl:template>"), body);
    st = t_style(s); if (!st) { printf("no stylesheet\n"); return; }
    d = t_doc("<r><x/></r>", "in.xml"); c = xsltNewTransformContext(st, d); res = xsltApplyStylesheetUser(st, d, NULL, NULL, NULL, c);
    printf("  state %d\n", c->state); t_show("result", res, st); if (res) xmlFreeDoc(res); xsltFreeTransformContext(c); xmlFreeDoc(d); xsltFreeStylesheet(st);
}
static int ask(xsltSecurityPrefsPtr s, xsltTransformContextPtr c, const char *v) { (void)s; (void)c; printf("  asked for %s\n", v); return strstr(v, "secret") == NULL; }
int main(void) {
    char big[3500]; xsltSecurityPrefsPtr sec; xmlDocPtr d; xsltStylesheetPtr st; int i;
    t_init(); xmlSetGenericErrorFunc(NULL, xml_generic); xsltSetGenericErrorFunc(NULL, xslt_generic);
    xmlRegisterDefaultOutputCallbacks(); xmlRegisterOutputCallbacks(w_match, w_open, w_write, w_close);
    run("xsl:document", "<xsl:document href='mem:a.xml'><a/></xsl:document>");
    run("exsl:document, not registered", "<e:document href='mem:x.xml'><a/></e:document>"); run("the same with a fallback", "<e:document href='mem:x.xml'><a/><xsl:fallback><f/></xsl:fallback></e:document>"); exsltCommonRegister();
    run("exsl:document, text", "<e:document href='mem:b.txt' method='text'>b &lt; c</e:document>");
    run("saxon:output", "<s:output file='mem:c.html' method='html'><p>c<br/></p></s:output>");
    run("redirect:write", "<r:write file='mem:d.xml'><d/></r:write>");
    run("other encoding", "<e:document href='mem:e.xml' encoding='ISO-8859-1'><e>caf&#233; &#8364;</e></e:document>");
    run("empty", "<e:document href='mem:empty.xml'/>"); run("empty text", "<e:document href='mem:empty.txt' method='text'><x/></e:document>");
    run("escaped name", "<e:document href='mem:a b%41.xml'><a/></e:document>");
    run("two", "<e:document href='mem:1.xml'><one><xsl:copy-of select='/'/></one></e:document><e:document href='mem:2.xml'><two/></e:document>");
    run("nested", "<e:document href='mem:outer.xml'><outer/><e:document href='mem:inner.xml'><inner/></e:document></e:document>");
    run("refused", "<e:document href='mem:refuse.xml'><a/></e:document>"); run("full", "<e:document href='mem:full.xml'><a/></e:document>");
    run("close fails", "<e:document href='mem:badclose.xml'><a/></e:document>");
    strcpy(big, "<e:document href='mem:full-big.txt' method='text'>"); for (i = 0; i < 300; i++) strcat(big, "0123456789"); strcat(big, "</e:document>"); run("full, much text", big);
    run("no such folder", "<e:document href='nowhere/x.xml'><a/></e:document>");
    run("on disk", "<e:document href='disk.xml'><a/></e:document>"); show_file("disk.xml");
    disk = 1; run("callback before the disk", "<e:document href='disk.xml'><a/></e:document>"); show_file("disk.xml");
    run("append goes to the disk", "<r:write file='disk.xml' append='yes'><a/></r:write><r:write file='disk.xml' append='yes'><b/></r:write>"); show_file("disk.xml"); disk = 0;
    sec = xsltNewSecurityPrefs(); xsltSetSecurityPrefs(sec, XSLT_SECPREF_WRITE_FILE, ask); xsltSetSecurityPrefs(sec, XSLT_SECPREF_WRITE_NETWORK, ask); xsltSetDefaultSecurityPrefs(sec);
    run("allowed", "<e:document href='mem:ok.xml'><a/></e:document>"); run("forbidden", "<e:document href='mem:secret.xml'><a/></e:document>");
    run("a missing folder is made", "<e:document href='made/x.xml'><a/></e:document>"); show_file("made/x.xml");
    printf("-- a run that writes its result\n"); d = t_doc("<m>1</m>", "in.xml"); st = t_style(SHEET(""));
    printf("  %d\n", xsltRunStylesheet(st, d, NULL, "mem:run-ok.xml", NULL, NULL)); printf("  %d\n", xsltRunStylesheet(st, d, NULL, "mem:run-secret.xml", NULL, NULL)); xmlFreeDoc(d); xsltFreeStylesheet(st);
    printf("-- asked directly\n"); printf("  %d %d\n", xsltCheckWrite(sec, NULL, BAD_CAST "ok.xml"), xsltCheckWrite(sec, NULL, BAD_CAST "secret.xml"));
    xsltSetDefaultSecurityPrefs(NULL); xsltFreeSecurityPrefs(sec);
    printf("-- the main result\n"); d = t_doc("<m>1</m>", "in.xml"); st = t_style(SHEET("<xsl:output encoding='ISO-8859-1'/>"));
    printf("  %d\n", xsltSaveResultToFilename("mem:main.xml", d, st, 0)); printf("  %d\n", xsltSaveResultToFilename("mem:refuse.xml", d, st, 0));
    printf("  %d\n", xsltRunStylesheet(st, d, NULL, "mem:run.xml", NULL, NULL)); xmlFreeDoc(d); xsltFreeStylesheet(st);
    st = t_style(SHEET("")); d = t_doc("<m>1</m>", "in.xml"); printf("  %d\n", xsltRunStylesheet(st, d, NULL, "made2/run.xml", NULL, NULL)); show_file("made2/run.xml"); xmlFreeDoc(d); xsltFreeStylesheet(st);
    xmlCleanupOutputCallbacks(); printf("still open: %d\n", open_now); return t_done();
}
