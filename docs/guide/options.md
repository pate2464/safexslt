# sxsltproc's options

`sxsltproc` takes the same options as `xsltproc`. This page lists every one of them, how the arguments
are read, and what the exit codes mean.

## Synopsis

```text
Usage: sxsltproc [options] stylesheet file [file ...]
```

Run with no argument at all, it prints that usage on standard output and exits 1. There is no
`--help`: an unknown option prints `Unknown option <name>` on standard error, then the same usage on
standard output, and exits 3.

## How the arguments are read

- The first argument that is not an option is the **stylesheet**. It is always read as XML, even under
  `--html`.
- Every argument after it is an **input document**. Each is transformed in turn, and each writes to the
  same `-o` target (overwriting it) or to standard output.
- `-` means standard input, for the stylesheet or for an input.
- A bare `-` ends the option check: the arguments written after it are document names, whether or not
  they look like options.
- An option that takes a value takes the next argument, whatever it looks like. `-o style.xsl in.xml`
  writes to `style.xsl` and transforms `in.xml`.
- A stylesheet that cannot be read or compiled ends the run before any input is read. An input that
  cannot be read or parsed is reported and the run goes on with the next one.

## Options

### Where the result goes

| Option | What it does |
|---|---|
| `-o FILE`, `-output FILE`, `--output FILE` | write the result to FILE instead of standard output. `-o -` writes to standard output and creates no file. |
| `--noout` | run the transformation but throw the result away: nothing reaches standard output. It does not affect `-o` — the file is still written. |
| `--debug` | dump the result tree to standard output instead of saving it. Only when the result goes to standard output and `--noout` was not given. |
| `--repeat` | run the transformation 20 times and keep the last result; two or more flags mean 100. Only when the result goes to standard output. |

### Parameters

| Option | What it does |
|---|---|
| `-param NAME VALUE`, `--param NAME VALUE` | pass a stylesheet parameter. NAME is a QName or a string of the form `{URI}NCName`; VALUE is an XPath expression, so a string value must be quoted (`'text'`) — or use `--stringparam`. |
| `-stringparam NAME VALUE`, `--stringparam NAME VALUE` | the same, but VALUE is a string and is quoted for you. A value holding both `'` and `"` is refused (exit 8). |

At most 31 pairs: the 32nd exits 2 with `too many params increase MAX_PARAMETERS`.

### Limits

| Option | What it does |
|---|---|
| `-maxdepth N`, `--maxdepth N` | the maximum depth of template recursion. Default 3000; only a positive number replaces it. |
| `-maxvars N`, `--maxvars N` | the maximum number of variables. Default 15000; the same rule. |
| `-seed-rand N`, `--seed-rand N` | seed the pseudo-random generator. Only a positive number is used. |
| `--huge` | relax the parser's hard limits: the document depth, the text and attribute sizes, and the entity-expansion caps. |

### Mistakes of libxslt

| Option | What it does |
|---|---|
| `--fixed` | give the answers that the specifications ask for where libxslt is wrong, instead of the same as libxslt. `xsltproc` has no such option. [This page](exact-and-fixed.md) lists what it changes. |

### Reading the documents

| Option | What it does |
|---|---|
| `--html` | read every INPUT as HTML. The stylesheet stays XML. |
| `-encoding NAME`, `--encoding NAME` | force the encoding of the inputs, over the encoding they declare. |
| `--novalid` | skip the DTD loading phase: no external DTD subset is loaded and no default attribute comes from the DTD. |
| `--nodtdattr` | do not take default attributes from the DTD. The external subset is still loaded. |
| `--xinclude` | run XInclude on every input before transforming it. |
| `--xincludestyle` | run XInclude on the stylesheet. |
| `--nonet` | refuse to fetch DTDs or entities over the network. |
| `--nodict` | do not use libxml2's string dictionary. It changes no output. |

### Resources and security

| Option | What it does |
|---|---|
| `--path PATHS` | extra places to look for resources: imports, includes, `document()`, XInclude, DTDs and entities. Pieces are separated by `;` on Windows and by `:` elsewhere; several flags accumulate and the 65th piece is refused. |
| `--catalogs` | use the SGML catalogs listed in `$SGML_CATALOG_FILES`. When the variable is not set, one line says so and the run continues. |
| `--nowrite` | refuse to write to any file or resource, and to create directories. |
| `--nomkdir` | refuse to create directories. Writing into a directory that already exists is still allowed. |
| `--writesubtree PATH` | allow writing only under PATH. |

The security options are read in order, and a later one replaces an earlier one that covers the same
thing: `--nowrite --writesubtree X` leaves writing under X allowed. A refused write is reported on
standard error and the run ends with code 9.

### Information

| Option | What it does |
|---|---|
| `-V`, `-version`, `--version` | print the versions of the libraries we mirror — libxml 2.11.9, libxslt 1.1.45, libexslt 8.25 — and carry on: a stylesheet written after `-V` is still transformed. |
| `-v`, `-verbose`, `--verbose` | show what the engine is doing on standard error. |
| `--load-trace` | print `Loaded URL="..." ID="..."` for every resource that is loaded successfully: the positionals, imports, `document()`, XInclude, external DTDs and entities. |
| `--profile`, `--norman` | collect profiling information. The counters are on; the table is not printed yet. |
| `--timing` | print on standard error how many milliseconds each step took: reading, applying, saving. |
| `--dumpextensions` | print the names of all extension functions, elements and modules. The real tool prints the same names in an order that changes from run to run. |

## Options that cancel each other

`--novalid` and `--nodtdattr` replace the parser's option set, and the real `xsltproc` works out that
replacement after the whole command line. So `--nonet` and `--huge` are dropped when either of those
two flags is present, in any order: `--nonet --novalid` behaves as if `--nonet` had never been
written. `--nodict` survives. `--novalid` wins when both are given.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | the run succeeded |
| 1 | no argument at all: the usage went to standard output |
| 2 | a malformed numeric option, or more than 31 parameters |
| 3 | an unknown option |
| 4 | the stylesheet could not be read |
| 5 | the stylesheet is not a stylesheet, or does not compile |
| 6 | an input could not be read or parsed, or XInclude failed on it |
| 7 | the result's output method is not supported on standard output |
| 8 | a `--stringparam` value contains both quote characters |
| 9 | the transformation produced no result, or the security options refused the `-o` file |
| 10 | the transformation was stopped by a terminating `xsl:message` |
| 11 | the output file could not be written |

With several inputs the code is the one of the last input that failed: a later success does not clear
an earlier failure.