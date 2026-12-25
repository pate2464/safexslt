//! The command line: every option of `xsltproc`, its usage text and its order of evaluation (xsltproc.c).

use super::*;

// ---- The option loops (xsltproc.c:555-756 and :775-866) -------------

/// `MAX_PARAMETERS` (xsltproc.c:76). The C's `nbparams` counts a name AND a
/// value as separate entries (:678-679, :690, :707), and the run dies with rc 2
/// once the count reaches 64 (:680-683, :709-712) — the 32nd pair.
pub(super) const MAX_PARAMETERS: usize = 64;

/// The defaults `usage` quotes (:491-492): the globals `xsltMaxDepth` /
/// `xsltMaxVars` start here, and a positive `--maxdepth`/`--maxvars` replaces
/// them. Probed: the real xsltproc's usage says 3000 / 15000.
pub(super) const DEFAULT_MAX_DEPTH: usize = 3000;

pub(super) const DEFAULT_MAX_VARS: usize = 15000;

/// What the option loop collects. Options whose EFFECT is not built yet are
/// still RECOGNISED: their token (and value) is consumed, so they never become
/// positionals.
#[derive(Debug, Default)]
pub(super) struct Opts {
    pub(super) params: Vec<Param>,
    pub(super) output: Option<String>,
    pub(super) max_depth: Option<usize>,
    pub(super) max_vars: Option<usize>,
    pub(super) noout: bool,
    /// `--html`: every INPUT positional goes through the HTML
    /// reader (xsltproc.c:314-334). The STYLESHEET stays XML (:818), so the
    /// EMBEDDED (`<?xml-stylesheet?>`) shape never sees it either.
    pub(super) html: bool,
    /// `--encoding NAME` (xsltproc.c:611-613): the `encoding` global
    /// handed to `xmlReadFile`/`htmlReadFile` for every INPUT (:328-330). It
    /// FORCES the input's decoding over its own declaration. The C reads
    /// `argv[++i]` unconditionally, so a missing value stores NULL — the same
    /// as no flag at all.
    pub(super) encoding: Option<String>,
    /// `--novalid` (:597-600): the C's `novalid` counter, which
    /// REPLACES the parse-option set after the loop (:759-760).
    pub(super) novalid: bool,
    /// `--nodtdattr` (:601-604): the `nodtdattr` counter, which
    /// replaces the set only when `novalid` is 0 (:761-762).
    pub(super) nodtdattr: bool,
    /// `--xinclude` (:664-667): the C's `xinclude` counter. Every
    /// INPUT goes through `xmlXIncludeProcessFlags(doc, XSLT_PARSE_OPTIONS)`
    /// before its transform (xsltproc.c:342-361), and a failure sets errorno 6
    /// and SKIPS that input. It also installs `ctxt->xinclude` (:380-383).
    pub(super) xinclude: bool,
    /// `--xincludestyle` (:668-671): the STYLESHEET document itself
    /// is processed (:821-834, return value ignored) and
    /// `xsltSetXIncludeDefault(1)` is called (:669).
    pub(super) xincludestyle: bool,
    /// The security block (:550-551 `xsltNewSecurityPrefs` +
    /// `xsltSetDefaultSecurityPrefs`, installed at :629-646). It is built IN
    /// THE OPTION LOOP, exactly like the C: every flag writes its slot(s) in
    /// argv order, so a LATER flag overwrites an EARLIER one in the same slot
    /// (`--nowrite --writesubtree X` leaves WRITE_FILE = the subtree check).
    /// The default is the memset block — every slot NULL, which skips both
    /// `xsltGetSecurityPrefs` tests ("always allowed, always create").
    pub(super) sec: SecurityPrefs,
    /// `--path` (:647-650): the C's `paths[]` array, which
    /// [`safexslt::parse::search::parse_path`] APPENDS to as each flag is read,
    /// so several flags accumulate. Installed with
    /// [`safexslt::parse::search::set_search_paths`] before the first read.
    pub(super) paths: Vec<String>,
    /// `--seed-rand` (:739-747): `sscanf("%d")` and ONLY a positive
    /// value reaches `srand()`, so `0`, a negative value and a non-number all
    /// leave the generator on xsltproc.c:538's `srand(time(NULL))`. A LATER flag
    /// replaces an EARLIER one (the C calls `srand` again). Installed with
    /// [`safexslt::rng::srand`] before the first read, like `paths`.
    pub(super) rng_seed: Option<usize>,
    /// `--nonet` (:626-628): the C's `options |= XML_PARSE_NONET`.
    /// The bit is WIPED by `--novalid` / `--nodtdattr`, which ASSIGN (not `|=`)
    /// the whole set at :759-762, so [`Self::nonet_in_force`] applies that wipe
    /// the way the C computes it AFTER the loop. Installed with
    /// [`safexslt::nonet::set_nonet`] before the first read.
    pub(super) nonet: bool,
    /// `--huge` (:736-738): the C's `options |= XML_PARSE_HUGE`.
    /// Like NONET it is set INSIDE the argv loop, so `--novalid` /
    /// `--nodtdattr` WIPE it with their ASSIGN at :759-762
    /// ([`Self::huge_in_force`]). The bit relaxes the parser's depth caps
    /// (element depth, stacked entity inputs, content-decl depth).
    pub(super) huge: bool,
    /// `--nodict` (:620-622, `nodict++`) / `-nodict`: the C ORs
    /// `XML_PARSE_NODICT` back in at :763-764, AFTER the `--novalid` /
    /// `--nodtdattr` ASSIGN, so the bit ALWAYS survives the loop. It disables
    /// libxml2's string dictionary — a memory optimisation with no output
    /// difference — so nothing downstream reads it (see
    /// [`safexslt::parse::ParseOptions::nodict`]).
    pub(super) nodict: bool,
    /// `-v` / `-verbose` / `--verbose` (:566-569): the C installs
    /// `xsltSetGenericDebugFunc(stderr, NULL)` INSIDE the loop, before the
    /// stylesheet is read, and nothing wipes it — from then on libxslt's
    /// attribute-set debug lines answer on stderr. Installed with
    /// [`safexslt::verbose::set_verbose`] before the first read, like `nonet`.
    pub(super) verbose: bool,
    /// `-load-trace` / `--load-trace` (:672-674): the C's
    /// `load_trace++` counter, checked by the process-wide loader on EVERY
    /// load that SUCCEEDS (xsltproc.c:155-161/177-183 — `Loaded URL="%s"
    /// ID="%s"` on stderr). Installed with [`safexslt::load_trace::set_load_trace`]
    /// before the first read, like `verbose`.
    pub(super) load_trace: bool,
    /// `-profile` / `--profile` / `-norman` / `--norman`
    /// (:617-625): the C's `profile` counter, which reaches the transform as the
    /// `stderr` profile stream (xsltproc.c:384-390/456-462 → transform.c:
    /// 5879-5881 `ctxt->profile = 1`). It turns the engine's template counters on (calls, time,
    /// call graph). Installed with
    /// [`safexslt::profile::set_profile`] before the first read, like `verbose`.
    pub(super) profile: bool,
    /// `-debug` / `--debug` (:562-563): the C's `debug++` counter.
    /// `xsltProcess` (:407-413) runs `xmlDebugDumpDocument(stdout, res)`
    /// INSTEAD of the save when the result goes to stdout without `--noout` —
    /// the dump REPLACES both `xsltSaveResultToFile` and the `cur->methodURI`
    /// refusal (:416-437, inside the non-debug `else`). Unlike `verbose` /
    /// `load_trace` it steers the CLI's own control flow, so it is THREADED
    /// ( [`Opts::debug`] → [`run_inputs_stamped`] → [`transform_one`]) rather
    /// than a thread-local bit.
    pub(super) debug: bool,
    /// `-repeat` / `--repeat` (:591-596): the C's `repeat`
    /// global. NOT a plain counter: the FIRST flag sets 20, ANY LATER one sets
    /// 100 (`if (repeat == 0) repeat = 20; else repeat = 100;`). The loop
    /// (xsltProcess :365-375) applies the stylesheet `repeat - 1` MORE times
    /// before the real one, re-reading the input and throwing each result
    /// away — INSIDE `output == NULL`, so `-o` skips it, and BEFORE the
    /// `noout` drop (:407) and the dump (:412). Like `debug` it steers the
    /// CLI's control flow, so it is THREADED ( [`Opts::repeat`] →
    /// [`run_inputs_stamped`] → [`transform_one`]).
    pub(super) repeat: u32,
    /// `--fixed`: correct the mistakes of libxslt instead of copying them. The real program has no such option.
    pub(super) fixed: bool,
    /// `--timing`: say on the error stream how long each step took.
    pub(super) timing: bool,
    /// `--dumpextensions`: print the names of all extensions, whatever else the command line asks for.
    pub(super) dump_extensions: bool,
}

impl Opts {
    /// The `options` global xsltproc.c:84 starts at and :759-764 may replace:
    ///
    /// ```text
    /// if (novalid != 0)      options = NOENT | NOCDATA;
    /// else if (nodtdattr)    options = NOENT | DTDLOAD | NOCDATA;
    /// ```
    ///
    /// Both are COUNTERS (`novalid++`, `nodtdattr++`), so repeating a flag is the same as saying it
    /// once. `--novalid` WINS when both are given: the `else if` never runs (probed: `<r/>` under
    /// either flag).
    ///
    /// The two sets differ from [`safexslt::parse::XSLT_PARSE_OPTIONS`] only in
    /// the DTD bits: NOENT and NOCDATA stay on (our tree has no entity-ref and
    /// no CDATA node kind, so both are always effectively on — see
    /// [`safexslt::parse::ParseOptions`]).
    pub(super) fn parse_opts(&self) -> safexslt::parse::ParseOptions {
        // NODICT is OR'd back in at :763-764, AFTER the ASSIGN, so
        // it survives the wipe in every shape; HUGE and NONET do not.
        let nodict = self.nodict;
        if self.novalid {
            safexslt::parse::ParseOptions {
                alone: false,
                noent: true,
                dtdload: false,
                dtdattr: false,
                nocdata: true,
                nonet: false,
                huge: false,
                nodict,
            }
        } else if self.nodtdattr {
            safexslt::parse::ParseOptions {
                alone: false,
                noent: true,
                dtdload: true,
                dtdattr: false,
                nocdata: true,
                nonet: false,
                huge: false,
                nodict,
            }
        } else {
            // With neither wipe flag the `options` global keeps
            // the NONET bit (xsltproc.c:626-628 ORs it, :759-762 only reassigns
            // under `--novalid`/`--nodtdattr`), so the positionals and the
            // `document()` road answer the refusal row under `--nonet`. The
            // same holds for HUGE (:736-738), which relaxes the parser's caps.
            safexslt::parse::ParseOptions {
                alone: false,
                nonet: self.nonet_in_force(),
                huge: self.huge_in_force(),
                nodict,
                ..safexslt::parse::XSLT_PARSE_OPTIONS
            }
        }
    }

    /// The `XML_PARSE_NONET` bit that SURVIVES the option loop.
    ///
    /// xsltproc.c:626-628 ORs it into `options`, then :759-762 ASSIGN the `--novalid` /
    /// `--nodtdattr` set — `options = XML_PARSE_NOENT | XML_PARSE_NOCDATA` (and `|
    /// XML_PARSE_DTDLOAD` for `--nodtdattr`) — which DROPS the bit. So the flag survives only when
    /// NEITHER is given, in any order (the C computes this after the loop, so `--novalid --nonet`
    /// wipes it too). Probed: `--nonet --novalid` and `--nonet --nodtdattr` answer the PLAIN http
    /// row, `--nonet` and `--nonet --huge` answer the refusal row (`--huge` only ORs, :736-738).
    pub(super) fn nonet_in_force(&self) -> bool {
        self.nonet && !self.novalid && !self.nodtdattr
    }

    /// The `XML_PARSE_HUGE` bit that SURVIVES the option loop: the same wipe as NONET (:736-738 ORs
    /// it inside the loop, :759-762 ASSIGN the `--novalid` / `--nodtdattr` set over it). Probed:
    /// 300 nested elements parse under `--huge`, and under `--huge --novalid`, `--novalid --huge`
    /// and `--huge --nodtdattr` they do not ("Excessive depth in document: 256").
    pub(super) fn huge_in_force(&self) -> bool {
        self.huge && !self.novalid && !self.nodtdattr
    }
}

/// The outcome of scanning argv: the C's own exits from the loops, the
/// NO-POSITIONAL shape (`cur` stays NULL → the input loop is skipped and
/// errorno 0 is returned — probed: `xsltproc --novalid` exits 0, no output),
/// or the run itself.
#[derive(Debug)]
pub(super) enum Scanned {
    /// The C returned from the option loop with this code (:682/:696/:720/:754).
    Exit(u8),
    /// No positional was found: rc 0, nothing happens.
    Empty,
    Run {
        style: String,
        inputs: Vec<String>,
        // Boxed: `Opts` carries the `SecurityPrefs` block, and an
        // unboxed variant would push `Scanned` past clippy's `large_enum_variant`
        // threshold. Built once per run in `scan`, moved once in `main`.
        opts: Box<Opts>,
    },
}

/// The long usage xsltproc.c:477-523 prints — byte for byte, including the two trailing spaces
/// ("starting from ", "information ") and the "entites" typo. Every #ifdef'd line (--debug, --html,
/// --catalogs, --xinclude) is present in the judge build. The two defaults are the CURRENT globals,
/// so an earlier `--maxdepth 50` makes usage say 50 (:491).
pub(super) fn usage_text(program: &str, max_depth: usize, max_vars: usize) -> String {
    format!(
        concat!(
            "Usage: {} [options] stylesheet file [file ...]\n",
            "   Options:\n",
            "\t--version or -V: show the version of libxml and libxslt used\n",
            "\t--verbose or -v: show logs of what's happening\n",
            "\t--output file or -o file: save to a given file\n",
            "\t--timing: display the time used\n",
            "\t--repeat: run the transformation 20 times\n",
            "\t--debug: dump the tree of the result instead\n",
            "\t--dumpextensions: dump the registered extension elements and functions to stdout\n",
            "\t--novalid skip the DTD loading phase\n",
            "\t--nodtdattr do not default attributes from the DTD\n",
            "\t--noout: do not dump the result\n",
            "\t--maxdepth val : increase the maximum depth (default {})\n",
            "\t--maxvars val : increase the maximum variables (default {})\n",
            "\t--huge: relax any hardcoded limit from the parser\n",
            "\t             fixes \"parser error : internal error: Huge input lookup\"\n",
            "\t--seed-rand val : initialize pseudo random number generator with specific seed\n",
            "\t--html: the input document is(are) an HTML file(s)\n",
            "\t--encoding: the input document character encoding\n",
            "\t--param name value : pass a (parameter,value) pair\n",
            "\t       name is a QName or a string of the form {{URI}}NCName.\n",
            "\t       value is an UTF8 XPath expression.\n",
            "\t       string values must be quoted like \"'string'\"\n or",
            "\t       use stringparam to avoid it\n",
            "\t--stringparam name value : pass a (parameter, UTF8 string value) pair\n",
            "\t--path 'paths': provide a set of paths for resources\n",
            "\t--nonet : refuse to fetch DTDs or entities over network\n",
            "\t--nowrite : refuse to write to any file or resource\n",
            "\t--nomkdir : refuse to create directories\n",
            "\t--writesubtree path : allow file write only with the path subtree\n",
            "\t--catalogs : use SGML catalogs from $SGML_CATALOG_FILES\n",
            "\t             otherwise XML Catalogs starting from \n",
            "\t         file:///etc/xml/catalog are activated by default\n",
            "\t--xinclude : do XInclude processing on document input\n",
            "\t--xincludestyle : do XInclude processing on stylesheets\n",
            "\t--load-trace : print trace of all external entites loaded\n",
            "\t--profile or --norman : dump profiling information \n",
            "\nProject libxslt home page: https://gitlab.gnome.org/GNOME/libxslt\n",
        ),
        program, max_depth, max_vars
    )
}

/// The ZERO-argument shape (xsltproc.c:533-535): `argc <= 1` prints the LONG usage on STDOUT
/// (printf, before `srand` and before any option is parsed) and returns 1. Probed: stdout = the
/// usage with the DEFAULT globals 3000/15000, stderr EMPTY, rc 1. The usage quotes argv[0] AS
/// INVOKED, exactly like `scan` does for the unknown-option arm. Returns the text and the code so a
/// unit test can pin both (a test cannot read its own stdout).
pub(super) fn zero_args_result() -> (String, u8) {
    let program = std::env::args().next().unwrap_or_default();
    (usage_text(&program, DEFAULT_MAX_DEPTH, DEFAULT_MAX_VARS), 1)
}

/// The four lines `-V` prints (xsltproc.c:582-590) — the versions of the build we mirror, captured
/// from the real binary (probed: `xsltproc -V style.xsl in.xml`). Printed DURING the option loop,
/// so a later unknown option still exits 3 AFTER the banner (:754 runs after :582).
pub(super) fn version_banner() {
    println!("Using libxml 21109, libxslt 10145 and libexslt 825");
    println!("xsltproc was compiled against libxml 21109, libxslt 10145 and libexslt 825");
    println!("libxslt 10145 was compiled against libxml 21109");
    println!("libexslt 825 was compiled against libxml 21109");
}

/// The whole of xsltproc.c:654-661's `--catalogs` body that we can
/// observe: `getenv` answers NULL ONLY when the variable is ABSENT, so a
/// PRESENT-but-EMPTY value takes the `xmlLoadCatalogs` branch and prints
/// NOTHING. Returns the stderr text to write, or `None`. Split out of the loop
/// so a unit test can pin it — a test cannot read its own stderr.
pub(super) fn catalogs_notice(value: Option<std::ffi::OsString>) -> Option<&'static str> {
    match value {
        None => Some("Variable $SGML_CATALOG_FILES not set\n"),
        Some(_) => None,
    }
}

/// How many of the arguments after an option belong to it.
fn values_of(option: &str) -> usize {
    match option {
        "-o" | "-output" | "--output" | "-encoding" | "--encoding" | "-writesubtree"
        | "--writesubtree" | "-path" | "--path" | "-maxdepth" | "--maxdepth" | "-maxvars"
        | "--maxvars" | "-seed-rand" | "--seed-rand" => 1,
        "-param" | "--param" | "-stringparam" | "--stringparam" => 2,
        _ => 0,
    }
}

/// Read the command line as xsltproc does, in two passes: all options up to a lone `-`, wherever they stand
/// (xsltproc.c:555-756), and then the names ([`find_positional`]).
pub(super) fn scan(args: &[String]) -> Scanned {
    let mut opts = Opts::default();
    let mut i = 0;
    while let Some(arg) = args.get(i) {
        if arg == "-" {
            break;
        }
        let values = values_of(arg);
        if arg.starts_with('-') {
            let first = args.get(i + 1);
            let outcome = match values {
                0 => opts.flag(arg),
                1 => opts.option(arg, first),
                _ => opts.parameter(arg, first.zip(args.get(i + 2))),
            };
            if let Err(code) = outcome {
                return Scanned::Exit(code);
            }
        }
        i += 1 + values;
    }
    if opts.dump_extensions {
        print!("{}", safexslt::extensions::registered_names());
    }
    match find_positional(args) {
        None => Scanned::Empty,
        Some((style, inputs)) => Scanned::Run {
            style,
            inputs,
            opts: Box::new(opts),
        },
    }
}

impl Opts {
    /// Apply an option without a value. The error is the exit code.
    fn flag(&mut self, name: &str) -> Result<(), u8> {
        match name {
            "-V" | "-version" | "--version" => version_banner(),
            "-v" | "-verbose" | "--verbose" => self.verbose = true,
            "-debug" | "--debug" => self.debug = true,
            "-noout" | "--noout" => self.noout = true,
            "-html" | "--html" => self.html = true,
            "-novalid" | "--novalid" => self.novalid = true,
            "-nodtdattr" | "--nodtdattr" => self.nodtdattr = true,
            "-nodict" | "--nodict" => self.nodict = true,
            "-nonet" | "--nonet" => self.nonet = true,
            "-huge" | "--huge" => self.huge = true,
            "-xinclude" | "--xinclude" => self.xinclude = true,
            "-xincludestyle" | "--xincludestyle" => self.xincludestyle = true,
            "-load-trace" | "--load-trace" => self.load_trace = true,
            "-profile" | "--profile" | "-norman" | "--norman" => self.profile = true,
            // Not a counter (xsltproc.c:591-596).
            "-repeat" | "--repeat" => self.repeat = if self.repeat == 0 { 20 } else { 100 },
            "-nowrite" | "--nowrite" => {
                self.sec.write_file = SecCheck::Forbid;
                self.sec.create_dir = SecCheck::Forbid;
                self.sec.write_network = SecCheck::Forbid;
            }
            "-nomkdir" | "--nomkdir" => self.sec.create_dir = SecCheck::Forbid,
            "-catalogs" | "--catalogs" => {
                let files = std::env::var_os("SGML_CATALOG_FILES");
                match &files {
                    Some(files) => safexslt::parse::catalog::load_catalogs(Some(files)),
                    None => eprint!("{}", catalogs_notice(None).unwrap_or_default()),
                }
            }
            "-fixed" | "--fixed" => self.fixed = true,
            "-timing" | "--timing" => self.timing = true,
            "-dumpextensions" | "--dumpextensions" => self.dump_extensions = true,
            _ => {
                eprintln!("Unknown option {name}");
                let program = std::env::args().next().unwrap_or_default();
                let max_depth = self.max_depth.unwrap_or(DEFAULT_MAX_DEPTH);
                let max_vars = self.max_vars.unwrap_or(DEFAULT_MAX_VARS);
                print!("{}", usage_text(&program, max_depth, max_vars));
                return Err(3);
            }
        }
        Ok(())
    }

    /// Apply an option with one value, which is missing when the option is the last argument. xsltproc notices that
    /// only for `--maxdepth`. With `--maxvars` and `--seed-rand` it crashes; we report those too.
    fn option(&mut self, name: &str, value: Option<&String>) -> Result<(), u8> {
        let number = || {
            let name = name.trim_start_matches('-');
            let Some(value) = value else {
                eprintln!("XSLT {name} value not specified!");
                return Err(2);
            };
            // Only a positive number changes anything.
            Ok(safexslt::parse_pos_int(value))
        };
        match name.trim_start_matches('-') {
            "maxdepth" => self.max_depth = number()?.or(self.max_depth),
            "maxvars" => self.max_vars = number()?.or(self.max_vars),
            "seed-rand" => self.rng_seed = number()?.or(self.rng_seed),
            "encoding" => self.encoding = value.cloned(),
            // Without a value nothing may be written.
            "writesubtree" => self.sec.write_file = SecCheck::Subtree(value.cloned()),
            "path" => {
                if let Some(value) = value {
                    safexslt::parse::search::parse_path(value, &mut self.paths);
                }
            }
            _ => self.output = value.cloned().or(self.output.take()),
        }
        Ok(())
    }

    /// Apply `--param` or `--stringparam`. Without a name and a value it has no effect.
    fn parameter(&mut self, option: &str, pair: Option<(&String, &String)>) -> Result<(), u8> {
        let Some((name, value)) = pair else {
            return Ok(());
        };
        let value = if option.ends_with("stringparam") {
            let Some(quoted) = safexslt::quote_stringparam(value) else {
                eprintln!("stringparam contains both quote and double-quotes !");
                return Err(8);
            };
            quoted
        } else {
            value.clone()
        };
        self.params.push(Param::xpath(name.clone(), value));
        // The name and the value count.
        if self.params.len() * 2 >= MAX_PARAMETERS {
            eprintln!("too many params increase MAX_PARAMETERS ");
            return Err(2);
        }
        Ok(())
    }
}

/// The stylesheet and the inputs (xsltproc.c:775-866). The stylesheet is the first argument that is neither an option
/// nor the value of one, or a lone `-`. Everything after it is an input, even when it looks like an option.
pub(super) fn find_positional(args: &[String]) -> Option<(String, Vec<String>)> {
    let mut i = 0;
    while let Some(arg) = args.get(i) {
        if !arg.starts_with('-') || arg == "-" {
            return Some((arg.clone(), args[i + 1..].to_vec()));
        }
        i += 1 + values_of(arg);
    }
    None
}
