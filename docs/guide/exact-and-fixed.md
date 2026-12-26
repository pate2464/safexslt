# One code base, two behaviours: exact and fixed

**Exact** is the default: every answer is libxslt's, its mistakes included. **Fixed** gives the answer the specification asks for where
libxslt is clearly wrong. Crashes, memory errors and endless recursion of the original are copied in neither.

## The choice

One branch and one code base, with exact as the default and fixed as a switch.

- Two long-lived branches would need every security fix and every change twice, and they drift apart. The known mistakes sit in few places
  (the table below), so the difference is small compared with the shared code.
- Two releases are still possible: the same source, built with another default.

| Who | How to get the fixed behaviour |
|---|---|
| `sxsltproc` | `--fixed` |
| Rust programs | `Compiler::mode(Mode::Fixed)` |
| Programs that load the C library (PHP, lxml) | the environment variable `SAFEXSLT_MODE=fixed`, or [the package `safexslt-fixed`](capi.md#packages), whose library has fixed as its default |

The variable is the addition to "a second build": one can try the fixed behaviour with an installed PHP, without another library.

## How it goes into the code

- `safexslt-xpath` gets a small `Mode` (exact or fixed). The conversions between numbers and strings are free functions that are called
  from many places, so the mode is a value of the thread, set by a guard when a compilation or a run starts. Each run keeps its own mode, also when
  a host runs several at once.
- Each fix is one `if` at the place that copies the mistake today, with the C source line that is wrong and the paragraph of the
  specification. A fix has a name, and the names are listed in this file.
- The exact mode is tested as today, against the real xsltproc. No line of its expected results may change.
- The fixed mode runs the same suites. A result may differ from libxslt only in cases on a list, each with the fix that causes it and an expected
  result written from the specification.

## Mistakes of the original that exact copies

Checked on 2026-12-24 with the real xsltproc 1.1.45: ours gave the same answer each time. The numbers in the first column are used in `tests/fixed`.

| # | What | Original (and ours) | Right |
|---|---|---|---|
| 1 | Large and small numbers as text: `1000000000000000000000`, `0.0000001` | `1e+21`, `1e-07` | all digits, never an exponent (XPath 4.2): `1000000000000000000000`, `0.0000001` |
| 2 | A number with an exponent: `number('1e3')`, `1e3 + 1` | `1000`, `1001` | `NaN`, a syntax error (XPath 3.7, 4.4) |
| 3 | Numbers with many digits are not read as the nearest one: `round(0.49999999999999994)` | `1` | `0` (XPath 4.4) |
| 4 | Operators need no space after them: `1 andy`, `10 div2` | read as `1 and y`, `10 div 2` | a syntax error (XPath 3.7) |
| 5 | `format-number(12345678901234567890, '0')` | `12345678901234570646` | `12345678901234567000`: the digits that are known, then zeros, as in the first row (XSLT 12.3, JDK) |
| 6 | Quotes in a pattern: `format-number(5, "0'x'")` | an error on standard error, then `5.0` | `5x` |
| 7 | `case-order` of `xsl:sort` | has no effect | orders `a` and `A` as asked (XSLT 10) |
| 8 | A single `}` in an attribute: `a="x{1}y}z"` | `x1`: the rest is lost, the run succeeds | an error (XSLT 7.6.2) |
| 9 | Text before an `xsl:param` in a template | dropped without a word | an error when the stylesheet is read, as for elements before it (XSLT 11.6) |
| 10 | `--param` and a variable of the same name in an imported stylesheet | replaces the variable | variables can't be set from outside, as for the main stylesheet |
| 11 | `math:constant('PI', 3)` | `3.1`: the point counts as a digit | `3.14`; the last digit is rounded |
| 12 | `crypto:rc4_encrypt('k', '')` | ends the run with `Stack usage error` | an empty string |
| 13 | Messages that name the wrong thing: `case-order="junk"`, the namespace of `xmlns` in `xsl:element`, a bad key in `rc4_decrypt` | `invalid value (null) for order`, `xsl:attribute`, `rc4_encrypt` | the real names |
| 14 | A `func:function` that calls itself more than about 330 times (Windows; about 1,600 on Linux) | gives no result, so numbers become `NaN`, and the run succeeds | goes on, up to the limit for templates |
| 15 | `id()` for an element whose id stands inside an entity | finds a copy outside the document: no parent element, no `following` or `preceding` | finds the element in the document |
| 16 | `saxon:line-number()` of a text | the line where the parser ended its first piece, which depends on line ends, characters and size | the line where the text ends |
| 17 | `--param n "key('k', '1')"`, `format-number(1.5, '0.0')`, `element-available('xsl:if')` | nothing found, a stack error, an internal error | the same answer as in the stylesheet |
| 18 | HTML in UTF-8 with one wrong byte | everything behind it is read as Latin-1, so later accents break too | only the wrong byte is replaced |
| 19 | `format-number` with digits of other scripts: `zero-digit="٠"` | other letters, such as `Ù` for each digit | the digits of that script (XSLT 12.3) |
| 20 | `format-number` of infinity: `format-number(1 div 0, '$0 EUR')` | `Infinity` | `$Infinity EUR`: the text around the digits stays (JDK) |
| 21 | `date:add` to a time without a time zone | puts a `Z` behind it, as if it were UTC | no time zone, as in the argument |
| 22 | `xsl:strip-space` and `xml:space="preserve"` in the document | the spaces are removed | the document wins (XSLT 3.4) |
| 23 | A variable with several nodes compared with a text: `<xsl:variable name="v">x<b>y</b></xsl:variable>`, `$v = 'xy'` | never equal | equal (XPath 3.4) |
| 24 | `id('  a')`, and the pattern `id('a b')` | finds nothing | blanks count only between the ids (XPath 4.1) |
| 25 | `position()` in the second or a later `xsl:sort` | the place in a list that is already half sorted, so the order looks random | the place in the unsorted list (XSLT 10) |
| 26 | The current node behind `xsl:apply-imports` that found no template | the last child that the built-in rule found a template for | the node of the template (XSLT 5.6) |
| 27 | `xsl:apply-templates` without `select` in the template of an attribute | processes the attribute's value as a text | nothing: an attribute has no children (XPath 5.3) |
| 28 | `xsl:number` on texts of a variable | counts texts without output escaping, and those of CDATA elements, apart from the others | counts every text (XSLT 7.7) |
| 29 | The order of a comment, text or processing instruction behind an element with content: `//d \| //comment()` in `<r><b><d/></b><!--c--></r>` | the comment first | document order: `d` first (XPath 5) |
| 30 | `set:leading` and `set:trailing` up to a namespace node: `set:leading(namespace::*, namespace::*[2])` | the whole first set | the nodes before it, or behind it (EXSLT) |
| 31 | `generate-id()` of the document node of a variable's tree, in a loop | the same id for the trees of all steps | an id of its own for each (XSLT 12.4) |
| 32 | A selection of dots alone: `/.//.`, `.//.` | the document alone; the nodes below the context node | all nodes; the context node too (XPath 2.5) |

Corrections 16 and 18 are in our parser. With the C library the calling program reads the document with its own libxml2, so there they have no
effect.

**A question of taste, not on the list:** numbers with a fraction have at most 15 digits, so `0.1 + 0.2` is `0.3`. XPath 4.2 asks for
`0.30000000000000004`. Most people prefer the short form, so fixed keeps it. Likewise `xsl:number` counts the attributes before an
attribute, although XPath knows no order of attributes; fixed does too.

More will turn up. The comments in the code mark many smaller ones (catalog lookups, the order of namespace nodes); each needs the same
check before it joins the list.

## Never copied

- A `func:function` that calls itself without end through a named template overflows the stack of the original. Ours stops with an error.
- Every read or write outside of memory, and use after free.

