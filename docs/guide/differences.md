# Where we differ from libxslt

The goal is byte-identical output: a stylesheet that `xsltproc` accepts should give the same bytes
here. Every change is measured against the real `xsltproc` (libxslt 1.1.45, libxml2 2.11.9) on
Windows and Linux, and a case passes when the output is identical byte for byte, or when both
programs report an error. The current scores are in the [README](../../README.md) and the recorded
baselines (`reports/baseline.json`, `reports/baseline-linux.json`).

This page lists the places where we are **not** identical. The last list is what stays as it is.

## The command-line tool

The engine itself passes every suite we compare it with: all of libxslt's and Xalan's test
programs, all the EXSLT tests, our own cases, and the DocBook and yelp-xsl real-world stylesheets, on
both Windows and Linux. The known gaps are around the edges:

- **Speed.** Faster on average. On Linux tiny runs take about 0.1 ms longer: see [performance.md](performance.md).
- **Order of reading.** Files that a stylesheet includes may be read before their turn, by other threads. Messages and output stay in
  their usual order.
- **Error text and exit codes.** When both programs fail on the same input, the exact wording on
  standard error, or which non-zero exit code is returned, can differ. The output itself (empty) is
  the same.
- **Rare encodings.** On Linux libxslt can read and write whatever the iconv of the system knows. We know the same charsets under
  the same names, compared character by character with glibc 2.39. Three things differ: names with a suffix such as
  `ISO-8859-1//TRANSLIT` count as unknown, HTML in little-endian UTF-32 without a declaration is refused (the original
  makes an empty document of it), and a system with another iconv (musl, macOS) knows other names than ours.
  On Windows, where the real program has no iconv, ours also knows `latin1`, windows-1251, windows-1252 and the
  Japanese charsets.
- **Texts of attributes.** In exact mode a template can be applied to the text of an attribute, as in libxslt. From there
  `preceding::node()` finds the attributes before it, but not their texts.
- **Very deep input.** Under `--huge`, `sxsltproc` reads, copies and writes documents of any depth. The
  real program crashes when it copies very deep ones. A stylesheet that is itself nested tens of
  thousands of levels deep crashes ours. Default limits (depth 256 for elements, 3000 for templates)
  match libxslt exactly.
- **macOS.** A weekly job runs the unit tests and the C library's test programs there. The comparison of
  `sxsltproc` with the real `xsltproc` is not run on macOS.

## The C library

The real `xsltproc`, compiled and linked as usual, runs on our library and passes all 370 of
libxslt's test programs. On Linux the XSLT tests of PHP, lxml and xmlstarlet pass on it too. These
differences are known:

- **Functions without effect.** About 80 exported names are steps inside libxslt's own compiler and run.
  They exist, but do nothing: [capi.md](capi.md#known-limits) names them.
- **Speed.** Real-world stylesheets take 1.1 to 1.2 times as long on average, tiny documents in a loop up
  to 2.5 times: see [performance.md](performance.md).
- **Internal errors.** A panic inside the library is caught at every exported function, which then
  answers NULL or -1. Running out of memory or stack still ends the program, as it does with libxslt.
- **libxml2.** The structure layouts are those of libxml2 2.11.9. Other versions are not tested.

## What stays different

These are known, and we leave them: copying them would make the program worse, or takes more code than it is worth for
input that nobody writes. If one of them matters to you, please say so.

Results:

- An endless recursion inside `func:function` crashes the real program. Ours stops with an error.
- When `id()` finds copies of the nodes of two different entities, their order can differ.
- `generate-id()` of the document node of a temporary tree repeats ids in the original. Ours does the same, but behind functions called
  in attributes of literal elements another tree can get the repeated id.
- `(A | B)[1]` and `(A | B)[last()]`, where A and B are nodes of different documents: the original can swap A and B after the first
  evaluation, so that the same expression gives another node the second time. Ours always gives the answer of the first time.
- `xsl:sort` with `lang` uses the order of letters of Unicode, corrected where Windows or glibc has another one. Words of the 32
  languages we test sort the same. Still different on Windows: letters that a language doesn't use (`ê` in Czech), Hawaiian, Sami and
  Berber alphabets, ancient Greek accents, letter-like symbols (`℃`), and Thai vowels without a consonant. On Linux, a text that
  only differs from another one in its symbols can come out on the other side of it.
- On Windows, ours writes files whose full path has 260 characters or more, and takes a `SOURCE_DATE_EPOCH` below -43200
  (the real program uses the current time then).
- On Windows, the address of a file with non-ASCII letters holds UTF-8 bytes (`b%C3%A9`), not the ones of the system's code page (`b%E9`).
- An HTML file of more than 10 MB in one piece, in Latin-1 without a declaration, can end up to 2,000 bytes earlier without `--huge`.

Messages only:

- `-v` prints an error in an attribute set before the other lines about the set, not between them, and `--debug` leaves out the `oldNs`
  line when the only `xml:` node of the result was dropped again.
- A broken file that is included twice has all of its messages repeated, not only some of them.
- The source line that is shown behind broken bytes, or behind a failed conversion, differs in a few shapes.
- With `--path` and a catalog, the row about the first try to open a file can come later or be missing, and a mistake in an entity of a
  catalog file is not reported. `--repeat --html` with an embedded stylesheet can lack a message.
- `xsl:number` with `lang` doesn't print that `lang` is not implemented.
- A C program that handles messages itself gets one with a line feed in it in two calls. The structures of imported
  stylesheets have only the fields that libxslt reads itself.

## Where to see the current state

- [README](../../README.md) — the score table and what the project is.
- [CHANGELOG.md](../../CHANGELOG.md) — what changed in each version, known problems.
- [SECURITY.md](../../SECURITY.md) — the security boundary and how to report a vulnerability.

If you hit a difference that is not on this page, please [open an issue](https://github.com/pate2464/safexslt/issues)
with the stylesheet, the input and the command you ran.