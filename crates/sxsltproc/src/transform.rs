//! What happens after the command line is read: compile the stylesheet, transform every input, write the results
//! and find the exit code (`xsltProcess` and the second loop of `main`, xsltproc.c:337-475 and 815-884).

use super::*;
use safexslt::parse::html::builder::HintRoad;
use safexslt::pipeline::DebugResult;
use safexslt::timing;
use safexslt::xinclude::Scope;

/// How the documents are read and what becomes of the results.
#[derive(Clone, Copy)]
pub(super) struct Run<'a> {
    pub(super) params: &'a [Param],
    pub(super) limits: Limits,
    /// The name given with `-o`, as libxslt gets it: names in the stylesheet are relative to it.
    pub(super) output: Option<&'a str>,
    /// The files that `-o` can mean, in the order in which to try them ([`file_target`]).
    pub(super) output_files: Option<&'a [String]>,
    pub(super) noout: bool,
    /// The inputs are HTML. The stylesheet is XML all the same.
    pub(super) html: bool,
    /// The encoding of the inputs, whatever they say themselves.
    pub(super) encoding: Option<&'a str>,
    pub(super) parse_opts: safexslt::parse::ParseOptions,
    pub(super) xinclude: Scope,
    pub(super) xincludestyle: bool,
    pub(super) debug: bool,
    /// How often to transform each input: 0 without `--repeat`.
    pub(super) repeat: u32,
    pub(super) sec: &'a SecurityPrefs,
}

/// A document that was read.
#[derive(Clone, Copy)]
pub(super) struct Source<'a> {
    pub(super) bytes: &'a [u8],
    /// The name on the command line, for messages.
    pub(super) name: &'a str,
    /// Where the document was found, a catalog or `--path` may have a say in that. Names inside are relative to it.
    pub(super) base: &'a str,
}

/// What an input means for the exit code. The code of the last failure counts, a later success doesn't clear it.
enum Step {
    Done,
    Failed(u8),
    /// The stylesheet is wrong: the other inputs are not looked at.
    End(u8),
}

impl Run<'_> {
    /// Compile the stylesheet, transform the inputs and answer the exit code.
    pub(super) fn run(&self, stylesheet: Source, inputs: &[String]) -> u8 {
        timing::expect(Some(stylesheet.name), true);
        let ahead = safexslt::compile::ReadAhead::start();
        let front = prepare_stylesheet_front(
            stylesheet.bytes,
            stylesheet.base,
            self.parse_opts,
            self.xincludestyle,
        );
        drop(ahead);
        let style = match front {
            // Never freed: the program ends after the last input, and taking a big stylesheet apart takes time.
            Ok(FrontStylesheet::Plain(style)) => std::mem::ManuallyDrop::new(style),
            // The document names its stylesheet in an <?xml-stylesheet?> instruction, so it is the input. The rest of
            // the command line is not looked at, and the document was read as XML (xsltproc.c:842-848).
            Ok(FrontStylesheet::Embedded(embedded)) => {
                let run = Run {
                    html: false,
                    encoding: None,
                    ..*self
                };
                return match run.input(&embedded.style, stylesheet) {
                    Step::Done => 0,
                    Step::Failed(code) | Step::End(code) => code,
                };
            }
            Err(error) => match self.report(&error, stylesheet) {
                Step::Done => return 0,
                Step::Failed(code) | Step::End(code) => return code,
            },
        };
        // Some errors of a stylesheet are only found when a run starts. libxslt finds all of them before it reads
        // an input.
        if let Err(error) = safexslt::validate_engine(&style) {
            eprintln!("{}", error.verbatim());
            return 5;
        }
        let mut exit_code = 0;
        for name in inputs {
            timing::start();
            timing::expect(Some(name), false);
            let Ok((bytes, base)) = read_document(name, self.html) else {
                emit_positional_load_failure(name, false);
                exit_code = 6;
                continue;
            };
            let input = Source {
                bytes: &bytes,
                name,
                base: &base,
            };
            match self.input(&style, input) {
                Step::Done => {}
                Step::Failed(code) => exit_code = code,
                Step::End(code) => return code,
            }
        }
        exit_code
    }

    /// Transform one input and write the result.
    fn input(&self, style: &Stylesheet, source: Source) -> Step {
        let mut run = *self;
        let mut again = None;
        // All but the last result are thrown away, only their messages are seen. The input is read again each time,
        // and XInclude is forgotten over that. Only the last run has it for `document()` (xsltproc.c:342-382).
        if self.repeat > 0 && self.output.is_none() {
            run.xinclude.loaded = false;
            for _ in 1..self.repeat {
                let result = run.transform(style, source.or(&again));
                timing::expect(None, true);
                if let Err(error @ Error::XInclude(..)) = result {
                    return self.report(&error, source);
                }
                run.xinclude.input = false;
                if let Ok((bytes, _)) = read_document(source.name, self.html) {
                    again = Some(bytes);
                }
            }
            run.xinclude.loaded = self.xinclude.loaded;
        }
        let source = source.or(&again);
        // The dump takes the place of the result, also of one that could not be written (xsltproc.c:403-437).
        if self.debug && self.output.is_none() && !self.noout {
            let result = run.transform_for_dump(style, source);
            self.applied(result.as_ref().err());
            return match result {
                Ok(result) => {
                    let _ = write_stdout(debug_dump_text(&result).as_bytes());
                    Step::Done
                }
                Err(error) => self.report(&error, source),
            };
        }
        let result = run.transform(style, source);
        if self.output.is_none() {
            self.applied(result.as_ref().err());
        }
        let ran = transformation_ran(result.as_ref().err());
        let step = match result {
            Ok(result) => self.save(style, &result),
            Err(error) => self.report(&error, source),
        };
        if self.output.is_some() && ran {
            timing::end(format_args!("Running stylesheet and saving result"));
        }
        step
    }

    /// With `--timing`, say how long the transformation took that ended with `error` or without one.
    fn applied(&self, error: Option<&Error>) {
        if !transformation_ran(error) {
            return;
        }
        if self.repeat > 0 {
            timing::end(format_args!("Applying stylesheet {} times", self.repeat));
        } else {
            timing::end(format_args!("Applying stylesheet"));
        }
    }

    fn transform(&self, style: &Stylesheet, source: Source) -> Result<SavedOutput, Error> {
        if self.html {
            safexslt::transform_prepared_html(
                style,
                source.bytes,
                self.params,
                self.limits,
                self.output,
                self.encoding,
                source.html_reader(),
                Some(source.base),
                self.parse_opts,
                self.xinclude,
                self.sec,
            )
        } else {
            safexslt::transform_prepared(
                style,
                source.bytes,
                source.base,
                self.params,
                self.limits,
                self.output,
                self.encoding,
                self.parse_opts,
                self.xinclude,
                self.sec,
            )
        }
    }

    /// Like [`Self::transform`], but the result stays a tree.
    fn transform_for_dump(&self, style: &Stylesheet, source: Source) -> Result<DebugResult, Error> {
        if self.html {
            safexslt::transform_prepared_html_debug(
                style,
                source.bytes,
                self.params,
                self.limits,
                self.output,
                self.encoding,
                source.html_reader(),
                Some(source.base),
                self.parse_opts,
                self.xinclude,
                self.sec,
            )
        } else {
            safexslt::transform_prepared_debug(
                style,
                source.bytes,
                source.base,
                self.params,
                self.limits,
                self.output,
                self.encoding,
                self.parse_opts,
                self.xinclude,
                self.sec,
            )
        }
    }

    /// Write the result of a transformation that succeeded.
    fn save(&self, style: &Stylesheet, result: &SavedOutput) -> Step {
        let Some(output) = self.output else {
            // In this order: with --noout nobody asks about the method (xsltproc.c:407-437).
            if self.noout {
                return Step::Done;
            }
            if let Some(method) = stdout_method_refusal(style) {
                eprintln!("Unsupported non standard output {method}");
                return Step::Failed(7);
            }
            timing::start();
            let written = emit(self.output_files, None, result, 0);
            timing::end(format_args!("Saving result"));
            return match written {
                Ok(()) => Step::Done,
                Err(_) => Step::Failed(11),
            };
        };
        // Asking for permission also makes the missing directories. A refusal is an error of the run, but the file is
        // written all the same (transform.c:6177-6190). No instruction runs any more, so the message has no place.
        let place = safexslt::error_context_line("runtime error", None, 0, None);
        let (answer, errno) =
            safexslt::parse::parser::check_write_ctx_errno(self.sec, output, Some(place.as_str()));
        if let Some(message) = save_check_message(answer, output) {
            eprintln!("{place}\n{message}");
        }
        match emit(self.output_files, self.output, result, errno) {
            Err(_) => Step::Failed(11),
            Ok(()) if answer <= 0 => Step::Failed(9),
            Ok(()) => Step::Done,
        }
    }

    /// Report a failure the way xsltproc does. What went wrong in a transformation is on the error stream already.
    fn report(&self, error: &Error, Source { name, base, .. }: Source) -> Step {
        let failed_run = |stdout_code| {
            let (code, lines) = failure_tail(name, base, self.output.is_some(), stdout_code);
            print_err_lines(&lines);
            Step::Failed(code)
        };
        match error {
            Error::StylesheetParse(_) => {
                eprintln!("cannot parse {name}");
                Step::End(4)
            }
            Error::Stylesheet(_) => {
                // Without a text everything was reported when it was found.
                if !error.verbatim().is_empty() {
                    eprintln!("{}", error.verbatim());
                }
                Step::End(5)
            }
            Error::InputParse(_) => {
                eprintln!("unable to parse {name}");
                Step::Failed(6)
            }
            Error::Runtime(_) => failed_run(9),
            Error::Stopped(_) => failed_run(10),
            // Reported when it happened (xsltproc.c:355-358).
            Error::XInclude(_) => Step::Failed(6),
            // The engine says which document could not be parsed, so these don't come here.
            Error::Xml(_) | Error::XmlBlock(..) | Error::Utf16MidStreamBadPair(..) => {
                eprintln!("{}", error.verbatim());
                Step::Failed(6)
            }
        }
    }
}

impl<'a> Source<'a> {
    /// The same document with the bytes that were read later, if there are any.
    fn or(self, later: &'a Option<Vec<u8>>) -> Self {
        let bytes = later.as_deref().unwrap_or(self.bytes);
        Source { bytes, ..self }
    }

    /// libxml2 looks up the name of an encoding differently for a file and for standard input.
    fn html_reader(&self) -> HintRoad {
        if is_stdin(self.name) {
            HintRoad::Stdin
        } else {
            HintRoad::File
        }
    }
}

/// Did the input get as far as the transformation?
fn transformation_ran(error: Option<&Error>) -> bool {
    !matches!(error, Some(Error::InputParse(_) | Error::XInclude(_)))
}

/// The output method that xsltproc refuses to write to standard output: one with a namespace, except XHTML
/// (xsltproc.c:416-437). Only the main stylesheet's own `xsl:output` counts. With `-o` an empty file is written instead.
fn stdout_method_refusal(style: &Stylesheet) -> Option<&str> {
    style.output.method_uri.as_ref()?;
    let method = style.output.method.as_deref().unwrap_or("");
    (method != "xhtml").then_some(method)
}

/// The tree of the result as `--debug` prints it (`xmlDebugDumpDocument`, xsltproc.c:412).
pub(super) fn debug_dump_text(result: &DebugResult) -> String {
    use safexslt::debugdump::{DumpDtd, DumpHead};
    let head = DumpHead {
        html: result.html,
        version: result.version.as_deref(),
        encoding: result.encoding.as_deref(),
        dtd: result.dtd.as_ref().map(|dtd| DumpDtd {
            name: &dtd.name,
            public: dtd.public.as_deref(),
            system: dtd.system.as_deref(),
        }),
    };
    safexslt::debugdump::dump_document(&result.doc, &head)
}
