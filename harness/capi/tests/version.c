#include "t.h"
int main(void) {
    t_init(); xsltInit(); xsltInit();
    printf("%d %s maxDepth %d maxVars %d\n", xsltLibxsltVersion, xsltEngineVersion, xsltMaxDepth, xsltMaxVars);
    return t_done();
}
