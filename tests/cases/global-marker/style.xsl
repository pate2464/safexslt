<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">

<!-- the FAILING-GLOBAL road's WHOLE log.

     Three raisers land here, in order, for EACH failing global:

     1. the variable-lookup hook. libxslt registers `xsltXPathVariableLookup`
        on the XPath context (variables.h:32); on a miss it raises
        `xsltTransformError(tctxt, NULL, tctxt->inst, "Variable '%s' has not
        been declared.\n", name)` (variables.c:2349-2358). `inst` is NULL, so
        xsltPrintErrorContext falls back to `ctxt->inst` — which
        xsltEvaluateGlobalVariable pinned to `comp->inst` at :1105 — and prints
        the `runtime error:` context line BEFORE the message (xsltutils.c:700-
        701/780).
     2. libxml2's OWN engine line. The lookup returns NULL, so the op raises
        `XP_ERROR0(XPATH_UNDEF_VARIABLE_ERROR)` (libxml2 2.11.9 xpath.c:13112)
        → `xmlXPathErr` (:705) → the message table's `"Undefined variable\n"`
        (:610) → error.c:413 `xmlFormatError` prints `XPath error : …`. It never
        touches `ctxt->state`, so it does not decide the exit code.
     3. the site. variables.c:1073 REPLACED `elem->name` with
        `xsltComputingGlobalVarMarker` (:44, `" var/param being computed"`) and
        :1169 reads it back on the FAILURE path — `elem->name` is restored only
        at `error:` (:1250), AFTER the message — so the text is
        `Evaluating global variable  var/param being computed failed`, TWO
        spaces, under the context line of the DECLARING element (:1166-1172).

     Two failing globals therefore print TWO of those triples: the walk has no
     state check (variables.c:1345-1353), so `g2` is evaluated after `g1`
     failed. `ok` on line 3 succeeds, so `g1` names line 4 and `g2` line 5 —
     a prefix captured outside `with_inst` would name line 3 for both.

     Judge: rc 10, empty stdout, and the six lines below BYTE-MATCH on stderr. -->
<xsl:variable name="ok" select="1"/>
<xsl:variable name="g1" select="$nope1"/>
<xsl:variable name="g2" select="$nope2"/>
<xsl:template match="/"><out>{$g1}{$g2}</out></xsl:template>

</xsl:stylesheet>