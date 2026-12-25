/* Repeated builds through the C library, for harness/docker/soak.py: soak record|run <folder> <seconds> <case list>
 * Each line of the list is "name<TAB>stylesheet<TAB>document". "record" writes each result to <folder>/<name>; "run" builds all
 * of them again and again, compares every result with that file, and prints a line of JSON every few seconds. */
#include <time.h>
#include <unistd.h>
#include <libexslt/exslt.h>
#include "tests/t.h"

typedef struct { char name[200], xsl[1000], xml[1000]; char *want; long len; } Case;
static Case cases[200];

static xmlChar *build(const Case *c, int *len) {
    static const char *params[] = {"generate.consistent.ids", "1", NULL}; /* else DocBook's ids are memory addresses */
    xmlChar *out = NULL;
    xsltStylesheetPtr st = xsltParseStylesheetFile(BAD_CAST c->xsl);
    xmlDocPtr doc = xmlReadFile(c->xml, NULL, XSLT_PARSE_OPTIONS | XML_PARSE_NONET), res = NULL;
    *len = 0;
    if (st && doc) res = xsltApplyStylesheet(st, doc, params);
    if (res && xsltSaveResultToString(&out, len, res, st) < 0) out = NULL;
    if (res) xmlFreeDoc(res);
    if (doc) xmlFreeDoc(doc);
    if (st) xsltFreeStylesheet(st);
    return out;
}
static void save(const char *dir, const char *name, const char *end, const xmlChar *s, int len) {
    char path[1500]; FILE *f;
    snprintf(path, sizeof path, "%s/%s%s", dir, name, end);
    if ((f = fopen(path, "wb"))) { if (s) fwrite(s, 1, len, f); fclose(f); }
}
/* The clock of the program that watches this one. In a virtual machine it can run ahead of the time of day. */
static time_t seconds(void) {
    struct timespec t;
    return clock_gettime(CLOCK_MONOTONIC, &t) ? time(NULL) : t.tv_sec;
}
static long rss_kb(void) {
    long pages = 0, all; FILE *f = fopen("/proc/self/statm", "r");
    if (f) { if (fscanf(f, "%ld %ld", &all, &pages) != 2) pages = 0; fclose(f); }
    return pages * (sysconf(_SC_PAGESIZE) / 1024);
}
int main(int argc, char **argv) {
    int n = 0, i, len, record; long done = 0, wrong = 0, rounds = 0; time_t start, last, now; char line[2300]; FILE *f;
    if (argc != 5 || !(f = fopen(argv[4], "r"))) return 2;
    record = !strcmp(argv[1], "record");
    while (n < 200 && fgets(line, sizeof line, f)) if (sscanf(line, "%199[^\t]\t%999[^\t]\t%999[^\n]", cases[n].name, cases[n].xsl, cases[n].xml) == 3) n++;
    fclose(f);
    t_init(); xmlSubstituteEntitiesDefault(1); xmlLoadExtDtdDefaultValue = 1; exsltRegisterAll();
    xsltSetGenericErrorFunc(NULL, t_quiet); xmlSetGenericErrorFunc(NULL, t_quiet);
    if (record) {
        for (i = 0; i < n; i++) {
            xmlChar *s = build(&cases[i], &len);
            if (!s) { fprintf(stderr, "%s: no result\n", cases[i].name); continue; }
            save(argv[2], cases[i].name, "", s, len); xmlFree(s);
        }
        return 0;
    }
    for (i = 0; i < n; i++) {
        snprintf(line, sizeof line, "%s/%s", argv[2], cases[i].name);
        if (!(f = fopen(line, "rb"))) return 2;
        fseek(f, 0, SEEK_END); cases[i].len = ftell(f); rewind(f);
        cases[i].want = malloc(cases[i].len + 1);
        if (fread(cases[i].want, 1, cases[i].len, f) != (size_t)cases[i].len) return 2;
        fclose(f);
    }
    start = last = seconds();
    do {
        for (i = 0; i < n; i++, done++) {
            xmlChar *s = build(&cases[i], &len);
            if (!s || len != cases[i].len || memcmp(s, cases[i].want, len)) { if (!wrong++) save(argv[2], cases[i].name, ".wrong", s, len); }
            if (s) xmlFree(s);
        }
        rounds++; now = seconds();
        if (now - last >= 5 || now - start >= atol(argv[3])) {
            last = now;
            printf("{\"done\": %ld, \"wrong\": %ld, \"rounds\": %ld, \"live_blocks\": %ld, \"rss_kb\": %ld}\n", done, wrong, rounds, t_live, rss_kb());
        }
    } while (now - start < atol(argv[3]));
    return wrong ? 1 : 0;
}
