//! The public API: [`Compiler`] makes an [`Xslt`], a [`Run`] of it makes an [`Output`].
//!
//! The engine prints its messages and reads and writes files by itself, as xsltproc does. Here a program gets the
//! messages as text and decides about the files, through settings of the thread the engine runs on.

use std::cell::RefCell;
use std::fmt;
use std::path::Path;
use std::sync::Arc;

use crate::compile::Stylesheet;
use crate::parse::XSLT_PARSE_OPTIONS;
use crate::parse::html::builder::HintRoad;
use crate::parse::parser::{
    ResourceReader, SecCheck, SecurityPrefs, install_resource_reader, output_unescaped_name,
};
use crate::{Error, Limits, Mode, Param, pipeline, runtime, stderr};

/// Compiles stylesheets.
///
/// ```no_run
/// use safexslt::Compiler;
///
/// let style = Compiler::new().compile_file("style.xsl")?;
/// let output = style.run().transform_file("input.xml")?;
/// std::fs::write("output.html", output.bytes()).unwrap();
/// # Ok::<(), safexslt::Failure>(())
/// ```
#[derive(Clone, Default)]
pub struct Compiler {
    base: String,
    loader: Option<ResourceReader>,
    mode: Mode,
}

impl Compiler {
    /// A compiler that reads files from disk.
    pub fn new() -> Self {
        Self::default()
    }

    /// The address of the stylesheet, a path or a URI. Names in `xsl:import`, `xsl:include` and `document()` are
    /// relative to it. Without one they are relative to the current directory.
    pub fn base(mut self, address: impl Into<String>) -> Self {
        self.base = address.into();
        self
    }

    /// Get every file from `load` and none from disk: imported stylesheets, `document()`, DTDs and external entities,
    /// while compiling and in every run of the stylesheet.
    ///
    /// `load` gets the address after it was joined with the base, and answers the bytes, or `None` when there is no
    /// such file or the stylesheet should not have it. It is called on another thread than the one that started the run.
    ///
    /// ```
    /// use safexslt::Compiler;
    ///
    /// let style = Compiler::new()
    ///     .base("mem/main.xsl")
    ///     .loader(|address| match address {
    ///         "mem/part.xsl" => Some(
    ///             br#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
    ///                   <xsl:template match="/"><imported/></xsl:template>
    ///                 </xsl:stylesheet>"#.to_vec(),
    ///         ),
    ///         _ => None,
    ///     })
    ///     .compile(
    ///         br#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
    ///               <xsl:import href="part.xsl"/>
    ///             </xsl:stylesheet>"#,
    ///     )?;
    /// assert_eq!(style.run().transform(b"<r/>")?.bytes(), b"<?xml version=\"1.0\"?>\n<imported/>\n");
    /// # Ok::<(), safexslt::Failure>(())
    /// ```
    pub fn loader(
        mut self,
        load: impl Fn(&str) -> Option<Vec<u8>> + Send + Sync + 'static,
    ) -> Self {
        self.loader = Some(Arc::new(move |address, _public_id, _no_network| {
            let bytes = load(address);
            if bytes.is_none() {
                // The engine leaves this line to whoever opens the files.
                stderr::line(format_args!("{}", runtime::loader_warning(address)));
            }
            bytes.map(|bytes| (address.to_string(), bytes))
        }));
        self
    }

    /// What to answer where libxslt makes a mistake: the same as libxslt, which is the default, or what the
    /// specifications ask for. It holds for the compilation and for every run of the stylesheet.
    pub fn mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }

    /// Compile a stylesheet from memory. Set [`Self::base`] first when it names other files.
    pub fn compile(&self, stylesheet: &[u8]) -> Result<Xslt, Failure> {
        let (result, messages) = on_engine_thread(&self.loader, self.mode, || {
            let style = pipeline::prepare(stylesheet, &self.base, XSLT_PARSE_OPTIONS)?;
            // Some errors are only looked for when a run starts. Here they belong to the compilation.
            runtime::validate_engine(&style)?;
            Ok(style)
        });
        match result {
            Ok(style) => Ok(Xslt {
                style: Arc::new(style),
                loader: self.loader.clone(),
                mode: self.mode,
                warnings: messages.into(),
            }),
            Err(error) => Err(Failure::new(&error, messages)),
        }
    }

    /// Compile a stylesheet file, which is always read from disk. Its path is the base for the names in it.
    pub fn compile_file(&self, path: impl AsRef<Path>) -> Result<Xslt, Failure> {
        let (bytes, address) = read_file(path.as_ref())?;
        self.clone().base(address).compile(&bytes)
    }
}

impl fmt::Debug for Compiler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Compiler")
            .field("base", &self.base)
            .field("loader", &self.loader.is_some())
            .field("mode", &self.mode)
            .finish()
    }
}

/// A compiled stylesheet.
///
/// Several threads can run it at the same time, and a clone shares the compiled form.
#[derive(Clone)]
pub struct Xslt {
    style: Arc<Stylesheet>,
    loader: Option<ResourceReader>,
    mode: Mode,
    warnings: Arc<str>,
}

impl Xslt {
    /// Start a run: set parameters and options on the answer, then give it the input.
    pub fn run(&self) -> Run<'_> {
        Run {
            xslt: self,
            params: Vec::new(),
            base: String::new(),
            html: false,
            encoding: None,
            xinclude: false,
            limits: Limits::default(),
            documents: Documents::Refuse,
        }
    }

    /// What the compiler had to say about a stylesheet that is usable all the same, in libxslt's words, one or more
    /// lines. Empty when there was nothing.
    pub fn warnings(&self) -> &str {
        &self.warnings
    }

    /// The `media-type` of the stylesheet's `xsl:output`.
    pub fn media_type(&self) -> Option<&str> {
        self.style.output.media_type.as_deref()
    }

    /// The `method` of the stylesheet's `xsl:output`. Without one, a result whose root element is `html` is written as
    /// HTML and every other one as XML.
    pub fn method(&self) -> Option<&str> {
        self.style.output.method.as_deref()
    }

    /// The `encoding` of the stylesheet's `xsl:output`, which the bytes of the output are in. The default is UTF-8.
    pub fn encoding(&self) -> Option<&str> {
        self.style.output.encoding.as_deref()
    }
}

impl fmt::Debug for Xslt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Xslt")
            .field("address", &self.style.doc_url)
            .field("method", &self.method())
            .finish_non_exhaustive()
    }
}

/// One run of a stylesheet, or several with the same settings.
#[derive(Debug, Clone)]
#[must_use = "a run does nothing until it gets an input"]
pub struct Run<'a> {
    xslt: &'a Xslt,
    params: Vec<Param>,
    base: String,
    html: bool,
    encoding: Option<String>,
    xinclude: bool,
    limits: Limits,
    documents: Documents,
}

impl Run<'_> {
    /// Set a global `xsl:param` to a string. The value is taken as it is, so it is safe for text from outside.
    ///
    /// A name in a namespace is written `{uri}name`.
    pub fn string_param(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.params.push(Param::literal(name, value));
        self
    }

    /// Set a global `xsl:param` to the value of an XPath expression, such as `3`, `true()` or `/doc/@id`.
    ///
    /// The expression can read files with `document()`. For text from outside use [`Self::string_param`].
    pub fn xpath_param(mut self, name: impl Into<String>, expression: impl Into<String>) -> Self {
        self.params.push(Param::xpath(name, expression));
        self
    }

    /// The address of the input, a path or a URI. Names in the input are relative to it.
    pub fn base(mut self, address: impl Into<String>) -> Self {
        self.base = address.into();
        self
    }

    /// Read the input as HTML, with the repairs a browser would make, instead of as XML.
    pub fn html(mut self, html: bool) -> Self {
        self.html = html;
        self
    }

    /// Read the input in this encoding, whatever it says itself.
    pub fn encoding(mut self, name: impl Into<String>) -> Self {
        self.encoding = Some(name.into());
        self
    }

    /// Replace the `xi:include` elements of the input by what they name before the run.
    pub fn xinclude(mut self, xinclude: bool) -> Self {
        self.xinclude = xinclude;
        self
    }

    /// How deep templates can call each other before the run fails, 3000 without this.
    pub fn max_depth(mut self, templates: usize) -> Self {
        self.limits.max_depth = templates;
        self
    }

    /// What happens to the result documents besides the main one. Without this they are refused.
    pub fn documents(mut self, documents: Documents) -> Self {
        self.documents = documents;
        self
    }

    /// Transform an input from memory.
    pub fn transform(&self, input: &[u8]) -> Result<Output, Failure> {
        let ((result, documents), messages) =
            on_engine_thread(&self.xslt.loader, self.xslt.mode, || {
                if self.documents == Documents::Collect {
                    collecting(|| self.apply(input))
                } else {
                    (self.apply(input), Vec::new())
                }
            });
        match result {
            Ok(saved) => Ok(Output {
                bytes: saved.bytes,
                documents,
                messages,
            }),
            Err(error) => Err(Failure::new(&error, messages)),
        }
    }

    /// Transform a file, which is always read from disk. Its path is the base for the names in it.
    pub fn transform_file(&self, path: impl AsRef<Path>) -> Result<Output, Failure> {
        let (bytes, address) = read_file(path.as_ref())?;
        self.clone().base(address).transform(&bytes)
    }

    fn apply(&self, input: &[u8]) -> Result<pipeline::SavedOutput, Error> {
        let style = &self.xslt.style;
        let encoding = self.encoding.as_deref();
        let checks = self.documents.checks();
        if self.html {
            pipeline::run_prepared_html(
                style,
                input,
                &self.params,
                self.limits,
                None,
                encoding,
                HintRoad::File,
                Some(self.base.as_str()).filter(|name| !name.is_empty()),
                XSLT_PARSE_OPTIONS,
                self.xinclude.into(),
                &checks,
            )
        } else {
            pipeline::run_prepared_encoded(
                style,
                input,
                &self.base,
                &self.params,
                self.limits,
                None,
                encoding,
                XSLT_PARSE_OPTIONS,
                self.xinclude.into(),
                &checks,
            )
        }
    }
}

/// What happens to the documents that a stylesheet writes besides its main result, with `exsl:document`,
/// `xsl:document` and their relatives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Documents {
    /// The run fails when the stylesheet tries.
    #[default]
    Refuse,
    /// They are in [`Output::documents`], and nothing is written to disk.
    Collect,
    /// They become files, and missing directories are made, as with xsltproc. The stylesheet picks the names, so only do
    /// this with one you trust. Relative names start at the current directory.
    Write,
}

impl Documents {
    fn checks(self) -> SecurityPrefs {
        let (write, create_dir) = match self {
            Documents::Refuse => (SecCheck::Forbid, SecCheck::Forbid),
            Documents::Collect => (SecCheck::Absent, SecCheck::Ignore),
            Documents::Write => (SecCheck::Absent, SecCheck::Absent),
        };
        SecurityPrefs {
            write_file: write.clone(),
            create_dir,
            write_network: write,
        }
    }
}

/// What a run made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    bytes: Vec<u8>,
    documents: Vec<Document>,
    messages: String,
}

impl Output {
    /// The main result, written the way `xsl:output` asks for and in its encoding.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The main result, without a copy.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// The documents besides the main one, with [`Documents::Collect`], in the order in which they were first written.
    pub fn documents(&self) -> &[Document] {
        &self.documents
    }

    /// The text of `xsl:message` and the engine's warnings, as xsltproc prints them on its error stream.
    pub fn messages(&self) -> &str {
        &self.messages
    }
}

/// A result document besides the main one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    name: String,
    bytes: Vec<u8>,
}

impl Document {
    /// The name the stylesheet gave it. It can be a path, also one that leads out of a directory with `..`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The document as bytes, in the encoding the stylesheet chose.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Why there is no result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    kind: FailureKind,
    messages: String,
}

/// Where a [`Failure`] comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FailureKind {
    /// The file given by its path can't be read.
    File,
    /// The stylesheet is not well-formed XML.
    StylesheetSyntax,
    /// The stylesheet is XML but not a valid stylesheet, or a file it imports can't be used.
    Stylesheet,
    /// The input can't be parsed, or an XInclude in it failed.
    Input,
    /// Something went wrong in the run.
    Run,
    /// The run was stopped, by `<xsl:message terminate="yes">` or by the engine after an error that ends it at once.
    Stopped,
}

impl Failure {
    fn new(error: &Error, mut messages: String) -> Self {
        let kind = match error {
            Error::StylesheetParse(_) => FailureKind::StylesheetSyntax,
            Error::Stylesheet(_) => FailureKind::Stylesheet,
            Error::Runtime(_) => FailureKind::Run,
            Error::Stopped(_) => FailureKind::Stopped,
            Error::InputParse(_)
            | Error::XInclude(_)
            | Error::Xml(_)
            | Error::XmlBlock(..)
            | Error::Utf16MidStreamBadPair(..) => FailureKind::Input,
        };
        // The text of an invalid stylesheet is left to the caller, everything else was reported when it happened.
        if kind == FailureKind::Stylesheet || messages.is_empty() {
            messages.push_str(error.verbatim());
        }
        Self { kind, messages }
    }

    /// Where the failure comes from.
    pub fn kind(&self) -> FailureKind {
        self.kind
    }

    /// Everything that was reported up to the failure, as xsltproc prints it on its error stream: `xsl:message` texts,
    /// warnings and the error with its file and line.
    pub fn messages(&self) -> &str {
        &self.messages
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.kind {
            FailureKind::File => "cannot read the file",
            FailureKind::StylesheetSyntax => "cannot parse the stylesheet",
            FailureKind::Stylesheet => "invalid stylesheet",
            FailureKind::Input => "cannot parse the input",
            FailureKind::Run => "the transformation failed",
            FailureKind::Stopped => "the transformation was stopped",
        };
        match self.messages.trim_end() {
            "" => f.write_str(what),
            messages => write!(f, "{what}: {messages}"),
        }
    }
}

impl std::error::Error for Failure {}

/// The bytes of a file and its address for the engine.
fn read_file(path: &Path) -> Result<(Vec<u8>, String), Failure> {
    match std::fs::read(path) {
        Ok(bytes) => Ok((bytes, path.to_string_lossy().into_owned())),
        Err(error) => Err(Failure {
            kind: FailureKind::File,
            messages: format!("{}: {error}", path.display()),
        }),
    }
}

/// Run `f` where the engine has the stack it needs, with this reader for files and this mode; answers its messages too.
fn on_engine_thread<T: Send>(
    loader: &Option<ResourceReader>,
    mode: Mode,
    f: impl FnOnce() -> T + Send,
) -> (T, String) {
    /// Puts the reader before back, for the case that the engine has to run on the caller's thread.
    struct Restore(Option<ResourceReader>);
    impl Drop for Restore {
        fn drop(&mut self) {
            install_resource_reader(self.0.take());
        }
    }
    let _mode = mode.enter();
    crate::run_on_deep_stack(|| {
        let _restore = Restore(install_resource_reader(loader.clone()));
        stderr::capture(f)
    })
}

thread_local! {
    /// The result documents of the run on this thread, while they are collected.
    static COLLECTED: RefCell<Option<Vec<Document>>> = const { RefCell::new(None) };
}

/// Run `f` and answer the result documents it writes along with its result.
fn collecting<T>(f: impl FnOnce() -> T) -> (T, Vec<Document>) {
    /// Ends the collection, also when `f` panics.
    struct End;
    impl Drop for End {
        fn drop(&mut self) {
            COLLECTED.with(|slot| slot.take());
        }
    }
    COLLECTED.with(|slot| slot.replace(Some(Vec::new())));
    let _end = End;
    let value = f();
    let documents = COLLECTED.with(|slot| slot.take()).unwrap_or_default();
    (value, documents)
}

/// Keep a result document if this run collects them. Like a file, a second one with the same name takes the place of
/// the first, or goes on after it with `append`.
pub(crate) fn collect_document(address: &str, bytes: &[u8], append: bool) -> bool {
    COLLECTED.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(documents) = slot.as_mut() else {
            return false;
        };
        let name = output_unescaped_name(address).unwrap_or_else(|| address.to_string());
        match documents.iter_mut().find(|d| d.name == name) {
            Some(document) => {
                if !append {
                    document.bytes.clear();
                }
                document.bytes.extend_from_slice(bytes);
            }
            None => documents.push(Document {
                name,
                bytes: bytes.to_vec(),
            }),
        }
        true
    })
}

#[cfg(test)]
mod tests;
