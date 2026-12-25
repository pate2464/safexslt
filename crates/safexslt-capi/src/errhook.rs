//! The error-handler STORAGE, the handler SELECTION the engine's sink runs, and the
//! message functions a host calls itself.
//!
//! libxslt keeps the host's error handler in two places:
//!
//! * the exported DATA symbols `xsltGenericError` / `xsltGenericErrorContext`
//!   (xsltutils.c:586-587), which [`set_generic_error_func`]
//!   (xsltutils.c:603-610) writes. They start at a DEFAULT function
//!   ([`default_error`]), never at NULL: hosts and libexslt call the symbol
//!   without a check. The debug pair works the same way.
//! * the transform context's `error` / `errctx` fields, which
//!   [`set_transform_error_func`] (xsltutils.c:742-748) writes. When they are
//!   set, BOTH `xsltTransformError` (xsltutils.c:773-776) and `xsltMessage`
//!   (xsltutils.c:501-504) route their calls through them instead of the
//!   generic symbols.
//!
//! The engine's logging road (safexslt's `DocFailures::note_*`) dispatches
//! through a thread-local SINK ([`safexslt::runtime::ErrorSink`]) that
//! apply.rs installs per run: [`build_error_sink`] is that closure — it
//! picks the handler PER CALL exactly like C (the context's `error`/`errctx`
//! when set, else the generic symbols) and calls it as `("%s", text)`, so a
//! `%` inside the text is data, never a format. Compile-time lines never ride
//! the sink (at compile the C's `xsltTransformError` has NO ctxt, so it always
//! takes the generic symbols, xsltutils.c:766-777): [`route_compile_lines`]
//! delivers them directly, one call per line.

use std::ffi::{CString, c_char, c_int, c_void};
use std::io::Write;
use std::sync::Arc;

use safexslt::runtime::{
    BareLine, BareSink, ErrorSink, LogCall, ParserError, install_bare_sink, install_log_sink,
};

use crate::apply::{XSLT_STATE_ERROR, XSLT_STATE_OK};
use crate::hostio::write_file;
use crate::libxml2::{
    __xmlGenericError, __xmlGenericErrorContext, __xmlLastError, __xmlStructuredError,
    __xmlStructuredErrorContext, XML_DOCUMENT_NODE, XML_HTML_DOCUMENT_NODE, XmlChar, XmlDoc,
    XmlError, XmlNode, XmlXPathParserContext, xmlCopyError, xmlGetLineNo, xmlXPathErr,
};
use crate::libxslt::{XsltStylesheet, XsltTransformContext};
use crate::pump::PumpEnd;

/// `XML_FROM_PARSER` and the like (xmlerror.h): who raised an error.
const XML_FROM_PARSER: c_int = 1;
const XML_FROM_HTML: c_int = 5;
const XML_FROM_IO: c_int = 8;
const XML_FROM_I18N: c_int = 27;
const XML_FROM_NAMESPACE: c_int = 3;
const XML_FROM_DTD: c_int = 4;
const XML_FROM_VALID: c_int = 23;

/// A host handler's type: libxml2's `xmlGenericErrorFunc` (xmlerror.h), variadic.
///
/// The ellipsis matters: on 64-bit ARM Apple systems variadic arguments travel on
/// the stack and named ones in registers, so a handler called through a type with
/// three named arguments reads garbage and crashes. The text goes out as the
/// argument of a `"%s"` format, so a `%` in it stays data.
type GenericErrorFn = unsafe extern "C" fn(*mut c_void, *const c_char, ...);

/// Call one host handler with `text` as the `"%s"` argument.
///
/// # Safety
///
/// `handler` is a code address the host handed [`set_generic_error_func`] or
/// [`set_transform_error_func`] and keeps live for the whole run; `errctx` is
/// the host's context pointer (NULL allowed — a handler must tolerate it);
/// `text` is handed to C truncated at its first NUL, the same rule copy-OUT uses.
unsafe fn call_handler(handler: *mut c_void, errctx: *mut c_void, text: &[u8]) {
    let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
    let c = CString::new(&text[..end]).unwrap_or_default();
    // SAFETY: `handler` is a code address the host installed and keeps live for
    // the whole run (the contracts above); `errctx` is its context pointer; the
    // CString stays alive across the call.
    unsafe {
        let f: GenericErrorFn = std::mem::transmute::<usize, GenericErrorFn>(handler as usize);
        crate::pump::on_host(|| f(errctx, c"%s".as_ptr(), c.as_ptr()));
    }
}

/// Where an error happened, in the parts `xsltPrintErrorContext` hands to the handler.
#[derive(Debug, PartialEq, Eq)]
struct Place<'a> {
    /// Whose error it is: "runtime error", "compilation error" or "error".
    kind: &'a [u8],
    file: Option<&'a [u8]>,
    line: Option<c_int>,
    name: Option<&'a [u8]>,
}

impl<'a> Place<'a> {
    /// Take the engine's finished line apart. `None` when the text is no such line.
    ///
    /// It is read from its end, because a file name can hold anything and an element name
    /// no space.
    fn parse(row: &'a str) -> Option<Place<'a>> {
        let kinds = ["runtime error", "compilation error", "error"];
        let kind = *kinds.iter().find(|kind| row.starts_with(**kind))?;
        let mut place = Place {
            kind: kind.as_bytes(),
            file: None,
            line: None,
            name: None,
        };
        let rest = &row[kind.len()..];
        if rest.is_empty() {
            return Some(place);
        }
        let is_name = |s: &str| !s.is_empty() && !s.contains([' ', '\n']);
        if let Some(name) = rest.strip_prefix(": element ") {
            place.name = Some(name.as_bytes());
            return is_name(name).then_some(place);
        }
        let mut file = rest.strip_prefix(": file ")?;
        if let Some((before, name)) = file.rsplit_once(" element ")
            && is_name(name)
        {
            (file, place.name) = (before, Some(name.as_bytes()));
        }
        if let Some((before, line)) = file.rsplit_once(" line ")
            && let Ok(line) = line.parse()
        {
            (file, place.line) = (before, Some(line));
        }
        place.file = Some(file.as_bytes());
        Some(place)
    }

    /// Call the handler as xsltutils.c:721-733 does. The formats must be C's own: a Python host finds
    /// the file, the line and the element by them.
    ///
    /// # Safety
    ///
    /// As for [`call_handler`].
    unsafe fn call(&self, handler: *mut c_void, errctx: *mut c_void) {
        let text = |s: &[u8]| CString::new(s).unwrap_or_default();
        let kind = text(self.kind);
        let (file, name) = (self.file.map(text), self.name.map(text));
        // SAFETY: the contract above; every format gets the arguments it names, and the
        // strings live across the call.
        unsafe {
            let f: GenericErrorFn = std::mem::transmute::<usize, GenericErrorFn>(handler as usize);
            let kind = kind.as_ptr();
            crate::pump::on_host(|| match (&file, self.line, &name) {
                (Some(file), Some(line), Some(name)) => f(
                    errctx,
                    c"%s: file %s line %d element %s\n".as_ptr(),
                    kind,
                    file.as_ptr(),
                    line,
                    name.as_ptr(),
                ),
                (Some(file), None, Some(name)) => f(
                    errctx,
                    c"%s: file %s element %s\n".as_ptr(),
                    kind,
                    file.as_ptr(),
                    name.as_ptr(),
                ),
                (Some(file), Some(line), None) => f(
                    errctx,
                    c"%s: file %s line %d\n".as_ptr(),
                    kind,
                    file.as_ptr(),
                    line,
                ),
                (Some(file), None, None) => {
                    f(errctx, c"%s: file %s\n".as_ptr(), kind, file.as_ptr())
                }
                (None, _, Some(name)) => {
                    f(errctx, c"%s: element %s\n".as_ptr(), kind, name.as_ptr())
                }
                (None, _, None) => f(errctx, c"%s\n".as_ptr(), kind),
            });
        }
    }
}

/// Call a handler as C code does that calls `xsltGenericError` itself: the text is the format.
/// A Python host shows such a message only when it starts with a `%s` or has `element %s` in it, so
/// those two stay arguments.
///
/// # Safety
///
/// As for [`call_handler`].
unsafe fn call_direct(handler: *mut c_void, errctx: *mut c_void, text: &str) {
    let (before, argument, after) = if let Some(rest) =
        text.strip_prefix("Found a top-level element ")
        && let Some((name, after)) = rest.split_once(' ')
    {
        ("Found a top-level element ", name, format!(" {after}"))
    } else if let Some((name, after)) = text.split_once(" : no namespace bound to prefix ") {
        // xsltutils.c:829 and :880: the prefix is an argument of its own.
        let (argument, local) = name.split_at(name.find(':').unwrap_or(name.len()));
        let after = format!("{local} : no namespace bound to prefix {after}");
        ("", argument, after)
    } else {
        (text, "", String::new())
    };
    let mut format = before.replace('%', "%%");
    if !argument.is_empty() {
        format += "%s";
    }
    format += &after.replace('%', "%%");
    let (format, argument) = (
        CString::new(format).unwrap_or_default(),
        CString::new(argument).unwrap_or_default(),
    );
    // SAFETY: the contract above; the format has at most one conversion, a `%s`.
    unsafe {
        let f: GenericErrorFn = std::mem::transmute::<usize, GenericErrorFn>(handler as usize);
        crate::pump::on_host(|| f(errctx, format.as_ptr(), argument.as_ptr()));
    }
}

/// The default error handler (xsltutils.c:574-584): print to the generic context, a
/// `FILE *`, or to stderr when there is none.
///
/// # Safety
///
/// `msg` is a C string and the arguments are those its conversions name.
pub(crate) unsafe extern "C" fn default_error(
    _ctx: *mut c_void,
    msg: *const c_char,
    mut args: ...
) {
    // SAFETY: the contract above; the default handler's context is a `FILE *` or NULL.
    ffi_guard!("xsltGenericError", unsafe {
        let text = crate::cprintf::format(msg, &mut args);
        let file = *core::ptr::addr_of!(crate::exports::xsltGenericErrorContext);
        if file.is_null() {
            let _ = std::io::stderr().write_all(&text);
        } else {
            write_file(file, &text);
        }
    })
}

/// The default debug handler (xsltutils.c:622-634): print to the debug context, a
/// `FILE *`, or nowhere when there is none.
///
/// # Safety
///
/// `msg` is a C string and the arguments are those its conversions name.
pub(crate) unsafe extern "C" fn default_debug(
    _ctx: *mut c_void,
    msg: *const c_char,
    mut args: ...
) {
    // SAFETY: the contract above; the default handler's context is a `FILE *` or NULL.
    ffi_guard!("xsltGenericDebug", unsafe {
        let file = *core::ptr::addr_of!(crate::exports::xsltGenericDebugContext);
        if !file.is_null() {
            write_file(file, &crate::cprintf::format(msg, &mut args));
        }
    })
}

/// The two generic symbols as they stand NOW.
///
/// Read per selection (per call, for the sink; per line, for the compile
/// road): a host may re-install between two calls, exactly as in C.
fn generic_pair() -> (*mut c_void, *mut c_void) {
    // SAFETY: the symbols are live process globals — a read of them, nothing
    // is written through the raw pointers here.
    unsafe {
        (
            *core::ptr::addr_of!(crate::exports::xsltGenericError),
            *core::ptr::addr_of!(crate::exports::xsltGenericErrorContext),
        )
    }
}

/// `xsltSetGenericErrorFunc` (xsltutils.c:603-610) — store the host's handler
/// and context in the exported DATA symbols the host reads back.
///
/// The context is stored FIRST (:605, the C's order). A NULL handler restores the
/// default one (:609), which prints to the context when the host gave a `FILE *`.
///
/// # Safety
///
/// `ctx` and `handler` are NULL or values the host owns and keeps for the
/// process's life (the symbols are process globals every later selection reads).
pub unsafe fn set_generic_error_func(ctx: *mut c_void, handler: *mut c_void) {
    // SAFETY: covered by the contract — the writes go through the two live
    // globals' own addresses.
    unsafe {
        *core::ptr::addr_of_mut!(crate::exports::xsltGenericErrorContext) = ctx;
        *core::ptr::addr_of_mut!(crate::exports::xsltGenericError) = if handler.is_null() {
            default_error as *const () as *mut c_void
        } else {
            handler
        };
    }
}

/// `xsltSetGenericDebugFunc` (xsltutils.c:654-661): the same for the debug pair.
///
/// # Safety
///
/// As for [`set_generic_error_func`].
pub unsafe fn set_generic_debug_func(ctx: *mut c_void, handler: *mut c_void) {
    // SAFETY: covered by the contract — both symbols are live process globals.
    unsafe {
        *core::ptr::addr_of_mut!(crate::exports::xsltGenericDebugContext) = ctx;
        *core::ptr::addr_of_mut!(crate::exports::xsltGenericDebug) = if handler.is_null() {
            default_debug as *const () as *mut c_void
        } else {
            handler
        };
    }
}

/// The handler and context a message of `ctxt` goes to: the context's own pair, else
/// the generic one (xsltutils.c:766-777).
///
/// # Safety
///
/// `ctxt` is NULL or a live transform context.
unsafe fn select_handler(ctxt: *mut XsltTransformContext) -> (*mut c_void, *mut c_void) {
    // SAFETY: the contract above.
    unsafe {
        if !ctxt.is_null() && !(*ctxt).error.is_null() {
            return ((*ctxt).error, (*ctxt).errctx);
        }
    }
    generic_pair()
}

/// `xsltPrintErrorContext` (xsltutils.c:664-733): the line that says where an error
/// happened; it also turns the run's state from OK to ERROR.
///
/// # Safety
///
/// Each pointer is NULL or a live object of the host.
pub(crate) unsafe fn print_error_context(
    ctxt: *mut XsltTransformContext,
    style: *mut XsltStylesheet,
    mut node: *mut XmlNode,
) {
    // SAFETY: the contract above; a document's fields are read only behind its type tag.
    unsafe {
        let (handler, errctx) = select_handler(ctxt);
        let mut kind = "error";
        if !ctxt.is_null() {
            if (*ctxt).state == XSLT_STATE_OK {
                (*ctxt).state = XSLT_STATE_ERROR;
            }
            if node.is_null() {
                node = (*ctxt).inst;
            }
            kind = "runtime error";
        } else if !style.is_null() {
            kind = "compilation error";
        }
        let mut line = 0;
        let mut file: *const XmlChar = core::ptr::null();
        let mut name: *const XmlChar = core::ptr::null();
        if !node.is_null() {
            if matches!((*node).type_, XML_DOCUMENT_NODE | XML_HTML_DOCUMENT_NODE) {
                file = (*node.cast::<XmlDoc>()).URL;
            } else {
                line = xmlGetLineNo(node);
                if !(*node).doc.is_null() {
                    file = (*(*node).doc).URL;
                }
                name = (*node).name;
            }
        }
        let bytes = |s: *const XmlChar| {
            (!s.is_null()).then(|| core::ffi::CStr::from_ptr(s.cast()).to_bytes())
        };
        let place = Place {
            kind: kind.as_bytes(),
            file: bytes(file),
            line: (line != 0).then_some(line as c_int),
            name: bytes(name),
        };
        if !handler.is_null() {
            place.call(handler, errctx);
        }
    }
}

/// `xsltTransformError` (xsltutils.c:750-784) with its message already formatted: the
/// context line, then the text.
///
/// # Safety
///
/// Each pointer is NULL or a live object of the host.
pub(crate) unsafe fn transform_error(
    ctxt: *mut XsltTransformContext,
    style: *mut XsltStylesheet,
    node: *mut XmlNode,
    text: &[u8],
) {
    // SAFETY: the contract above.
    unsafe {
        // Chosen before the context line, whose handler could install another one.
        let (handler, errctx) = select_handler(ctxt);
        print_error_context(ctxt, style, node);
        if !handler.is_null() {
            call_handler(handler, errctx, text);
        }
    }
}

/// `xsltSetTransformErrorFunc` (xsltutils.c:742-748) — store the run's handler
/// and context on the transform context's `error` / `errctx` fields.
///
/// A NULL `ctxt` answers silently: libxslt dereferences it at :746 (a crash),
/// so a NULL here is a recorded safe divergence — no host passes one
/// (xsltproc.c:376-390 always hands a live context).
///
/// # Safety
///
/// `ctxt` is NULL or a live mirror context [`crate::context::new_transform_context`]
/// handed back (or a host context of the same layout); `ctx`/`handler` are NULL
/// or host-owned values kept live for the whole run.
pub unsafe fn set_transform_error_func(
    ctxt: *mut XsltTransformContext,
    ctx: *mut c_void,
    handler: *mut c_void,
) {
    if ctxt.is_null() {
        return;
    }
    // SAFETY: covered by the contract — the two fields are the mirror's own.
    unsafe {
        (*ctxt).error = handler;
        (*ctxt).errctx = ctx;
    }
}

/// The engine's logging SINK for one run: pick the handler per call exactly
/// like C, then call it with `("%s", msg)`.
///
/// Every walk-time entry the engine logs (`xsltTransformError`'s two calls —
/// the context line then the message, xsltutils.c:780-782 — and `xsltMessage`'s
/// content + `"\n"`, :522-524) arrives here as one finished string. The
/// selection mirrors C: the context's `error`/`errctx` when set (:773-776 /
/// :501-504), else the generic symbols. A NULL handler answers the default's
/// bytes — stderr (the default vfprintf's to the context, stderr when NULL,
/// :578-584).
///
/// `ctxt_ptr` is the run's mirror context as a usize — a raw pointer is not
/// `Send`, so it rides into the worker as the apply road's `ctxt_ptr` pattern
/// does; 0 answers the C's NULL-ctxt arms. The context is host-owned and lives
/// until after the apply returns, so every read below is inside its life.
pub fn build_error_sink(ctxt_ptr: usize) -> ErrorSink {
    Arc::new(move |call: LogCall<'_>| {
        // SAFETY: the mirror context (when non-zero) is the host's live context
        // for the whole run; the generic symbols are live process globals; the
        // handler is a code address the host installed and keeps live.
        unsafe {
            let (handler, errctx) = select_handler(ctxt_ptr as *mut XsltTransformContext);
            // Only a host that wrote NULL into the symbol itself has none.
            if handler.is_null() {
                match call {
                    LogCall::Place(row) => eprintln!("{row}"),
                    LogCall::Text(text) => eprint!("{text}"),
                    LogCall::LineEnd => eprintln!(),
                }
                return;
            }
            match call {
                LogCall::Place(row) => match Place::parse(row) {
                    Some(place) => place.call(handler, errctx),
                    None => call_handler(handler, errctx, format!("{row}\n").as_bytes()),
                },
                LogCall::Text(text) => call_handler(handler, errctx, text.as_bytes()),
                LogCall::LineEnd => call_direct(handler, errctx, "\n"),
            }
        }
    })
}

/// The same sink, called on the thread the host runs on: a host may keep its log in a
/// variable of that thread.
pub fn on_host_thread(sink: ErrorSink, pump: Arc<PumpEnd>) -> ErrorSink {
    Arc::new(move |call: LogCall<'_>| {
        let sink = Arc::clone(&sink);
        pump.dispatch(match call {
            LogCall::Place(row) => {
                let row = row.to_owned();
                Box::new(move || sink(LogCall::Place(&row)))
            }
            LogCall::Text(text) => {
                let text = text.to_owned();
                Box::new(move || sink(LogCall::Text(&text)))
            }
            LogCall::LineEnd => Box::new(move || sink(LogCall::LineEnd)),
        });
    })
}

/// `xmlXPathErrorMessages` (xpath.c:604-632): the place of a text is its error code.
const XPATH_MESSAGES: [&str; 28] = [
    "Ok",
    "Number encoding",
    "Unfinished literal",
    "Start of literal",
    "Expected $ for variable reference",
    "Undefined variable",
    "Invalid predicate",
    "Invalid expression",
    "Missing closing curly brace",
    "Unregistered function",
    "Invalid operand",
    "Invalid type",
    "Invalid number of arguments",
    "Invalid context size",
    "Invalid context position",
    "Memory allocation error",
    "Syntax error",
    "Resource error",
    "Sub resource error",
    "Undefined namespace prefix",
    "Encoding error",
    "Char out of XML range",
    "Invalid or incomplete context",
    "Stack usage error",
    "Forbidden variable",
    "Operation limit exceeded",
    "Recursion limit exceeded",
    "?? Unknown error ??",
];

/// The sink of one run for the lines without a context line.
///
/// libxml2 keeps its handlers per thread, so every line is raised on the host's own
/// thread, by libxml2 itself: a structured handler then gets a complete error record.
pub fn build_bare_sink(ctxt_ptr: usize, pump: Arc<PumpEnd>) -> BareSink {
    Arc::new(move |line: BareLine<'_>| pump.dispatch(bare_job(ctxt_ptr, line)))
}

/// Raise a finished text through the calling thread's `xmlGenericError`.
pub(crate) fn raise_libxml2_text(text: &str) {
    // SAFETY: libxml2's own variables of the host's thread.
    crate::pump::on_host(|| unsafe {
        let handler = *__xmlGenericError();
        if !handler.is_null() {
            call_handler(handler, *__xmlGenericErrorContext(), text.as_bytes());
        }
    });
}

/// Raise a finished text through `xsltGenericError`.
pub(crate) fn raise_libxslt_text(text: &[u8]) {
    let (handler, errctx) = generic_pair();
    if !handler.is_null() {
        // SAFETY: the handler the host installed, or the default one.
        unsafe { call_handler(handler, errctx, text) };
    }
}

/// The call that raises one line, ready for the thread the host runs on.
fn bare_job(ctxt_ptr: usize, line: BareLine<'_>) -> Box<dyn FnOnce() + Send> {
    match line {
        BareLine::XPath { message, source } => {
            let code = message_code(message);
            let source = source.map(|(expr, pos)| (expr.to_owned(), pos));
            Box::new(move || raise_xpath(ctxt_ptr, code, source))
        }
        BareLine::Parser(error) => {
            let error = error.clone();
            Box::new(move || raise_parser(&error))
        }
        BareLine::Libxml2(text) => {
            let text = text.to_owned();
            Box::new(move || raise_libxml2_text(&text))
        }
        BareLine::Libxslt(text) => {
            let text = text.to_owned();
            Box::new(move || {
                let (handler, errctx) = generic_pair();
                if !handler.is_null() {
                    // SAFETY: the handler the host installed, or the default one.
                    unsafe { call_direct(handler, errctx, &text) };
                }
            })
        }
    }
}

/// The compile-time counterpart of [`build_bare_sink`]: nothing runs on another thread.
pub(crate) struct CompileSink {
    before: Option<BareSink>,
}

impl CompileSink {
    /// Raise the errors of the files this thread loads as libxml2 does.
    pub(crate) fn here() -> CompileSink {
        CompileSink {
            before: install_bare_sink(Some(Arc::new(|line: BareLine<'_>| bare_job(0, line)()))),
        }
    }
}

/// The counterpart of a run's sinks for what a host evaluates outside one.
pub(crate) struct ContextSinks {
    before: Option<ErrorSink>,
    _bare: CompileSink,
}

impl ContextSinks {
    /// Report to the handlers of the context at the address `ctxt`.
    pub(crate) fn of(ctxt: usize) -> ContextSinks {
        ContextSinks {
            before: install_log_sink(Some(build_error_sink(ctxt))),
            _bare: CompileSink::here(),
        }
    }
}

impl Drop for ContextSinks {
    fn drop(&mut self) {
        install_log_sink(self.before.take());
    }
}

impl Drop for CompileSink {
    fn drop(&mut self) {
        install_bare_sink(self.before.take());
    }
}

/// Raise an error of the XML parser as `__xmlRaiseError` does (error.c:477-670), which
/// libxml2 does not export: a structured handler gets the record, a generic one the pieces
/// of `xmlReportError` (error.c:263-440).
fn raise_parser(error: &ParserError) {
    let text = |s: &str| CString::new(s).unwrap_or_default();
    let file = error.file.as_deref().map(text);
    let names = error.names.each_ref().map(|n| n.as_deref().map(text));
    let message = text(&error.message);
    let ptr = |s: &Option<CString>| match s {
        Some(s) => s.as_ptr().cast_mut().cast::<XmlChar>(),
        None => core::ptr::null_mut(),
    };
    let domain = match () {
        () if error.head.starts_with("namespace") => XML_FROM_NAMESPACE,
        () if error.head.starts_with("parser") => XML_FROM_PARSER,
        () if error.head.starts_with("HTML") => XML_FROM_HTML,
        () if error.head.starts_with("I/O") => XML_FROM_IO,
        () if error.head.starts_with("encoding") => XML_FROM_I18N,
        // SAX2.c:112 raises its own two as errors of the DTD, valid.c:155 the rest.
        () if error.message.starts_with("xml:id : ") => XML_FROM_DTD,
        () => XML_FROM_VALID,
    };
    let mut record = XmlError {
        domain,
        code: error.code,
        message: message.as_ptr().cast_mut().cast(),
        level: error.level,
        file: ptr(&file),
        line: error.line,
        str1: ptr(&names[0]),
        str2: ptr(&names[1]),
        str3: ptr(&names[2]),
        int1: error.number,
        int2: error.column,
        ctxt: core::ptr::null_mut(),
        node: core::ptr::null_mut(),
    };
    // SAFETY: the variables are libxml2's own for this thread, the record's strings live to
    // the end of this function, and `xmlCopyError` frees what the last error held.
    unsafe {
        xmlCopyError(&mut record, __xmlLastError());
        let structured = *__xmlStructuredError();
        if !structured.is_null() {
            type StructuredFn = unsafe extern "C" fn(*mut c_void, *mut XmlError);
            let f = std::mem::transmute::<usize, StructuredFn>(structured as usize);
            f(*__xmlStructuredErrorContext(), &mut record);
            return;
        }
        let place = match &error.file {
            Some(file) => format!("{file}:{}: ", error.line),
            None if domain == XML_FROM_PARSER => format!("Entity: line {}: ", error.line),
            None => String::new(),
        };
        let (domain, word) = error.head.rsplit_once(' ').unwrap_or(("", &error.head));
        let (element, domain) = domain.rsplit_once(": ").unwrap_or(("", domain));
        let element = match element {
            "" => String::new(),
            element => format!("{element}: "),
        };
        let mut pieces = vec![
            place,
            element,
            format!("{domain} "),
            format!("{word} : "),
            // error.c:415-420 adds the line end that a message lacks.
            format!(
                "{}\n",
                error.message.strip_suffix('\n').unwrap_or(&error.message)
            ),
        ];
        pieces.extend(error.context.iter().map(|row| format!("{row}\n")));
        for piece in pieces.iter().filter(|piece| !piece.is_empty()) {
            let handler = *__xmlGenericError();
            if !handler.is_null() {
                call_handler(handler, *__xmlGenericErrorContext(), piece.as_bytes());
            }
        }
    }
}

/// Raise an XPath error in the run's XPath context, as the evaluator does (xpath.c:704-756).
fn raise_xpath(ctxt_ptr: usize, code: c_int, source: Option<(String, usize)>) {
    let ctxt = ctxt_ptr as *mut XsltTransformContext;
    let source = source.and_then(|(expr, pos)| Some((CString::new(expr).ok()?, pos)));
    // SAFETY: the run's context (or none) is live on the host's side for the whole run; the
    // parser context is ours, all fields zero but those `xmlXPathErr` reads.
    unsafe {
        let mut parser: XmlXPathParserContext = core::mem::zeroed();
        if !ctxt.is_null() {
            parser.context = (*ctxt).xpathCtxt.cast();
        }
        if let Some((expr, pos)) = &source {
            parser.base = expr.as_ptr().cast();
            parser.cur = parser.base.add((*pos).min(expr.as_bytes().len()));
        }
        xmlXPathErr(&mut parser, code);
    }
}

/// Deliver the COMPILE-time diagnostic lines through the GENERIC handler.
///
/// At compile time the C's `xsltTransformError(NULL, style, node, …)` has no
/// ctxt, so it ALWAYS takes the generic symbols (xsltutils.c:766-777) — a
/// transform context's handler is never consulted. ONE call per line: the C's
/// format strings end in `\n` (:716-727, :782), so each line gains one here.
/// A NULL generic handler answers the default's bytes (stderr) — the same
/// bytes the CLI's `report` writes for these lines.
///
/// An entry may hold several lines. An XPath error is not libxslt's: libxml2 raises it, with
/// the expression and the offset when the lines show them.
pub fn route_compile_lines(lines: &[String]) {
    let rows: Vec<(usize, &str)> = (lines.iter().enumerate())
        .flat_map(|(entry, text)| text.split('\n').map(move |row| (entry, row)))
        .collect();
    let is_message = |row: &str| Place::parse(row).is_none() && !row.starts_with("XPath error : ");
    let mut at = 0;
    while at < rows.len() {
        let row = rows[at].1;
        at += 1;
        if let Some(message) = row.strip_prefix("XPath error : ") {
            let caret = rows.get(at + 1).and_then(|(_, row)| row.strip_suffix('^'));
            let source = match caret {
                Some(pad) if pad.bytes().all(|b| b == b' ') => {
                    at += 2;
                    Some((rows[at - 2].1.to_owned(), pad.len()))
                }
                _ => None,
            };
            raise_xpath(0, message_code(message), source);
            continue;
        }
        // SAFETY: the generic handler is the host's, live as long as it is set.
        unsafe {
            let (handler, errctx) = generic_pair();
            let Some(place) = Place::parse(row) else {
                if !handler.is_null() {
                    call_direct(handler, errctx, &format!("{row}\n"));
                }
                continue;
            };
            // The message after its place goes out in one call, also when it has several rows.
            let start = at;
            while (rows.get(at)).is_some_and(|(entry, row)| {
                is_message(row) && (at == start || *entry == rows[start].0)
            }) {
                at += 1;
            }
            if handler.is_null() {
                continue;
            }
            place.call(handler, errctx);
            if at > start {
                let text: Vec<&str> = rows[start..at].iter().map(|(_, row)| *row).collect();
                call_handler(handler, errctx, format!("{}\n", text.join("\n")).as_bytes());
            }
        }
    }
}

/// The error code of an entry of [`XPATH_MESSAGES`]; an unknown text gets the last one.
fn message_code(message: &str) -> c_int {
    let at = XPATH_MESSAGES.iter().position(|text| *text == message);
    at.unwrap_or(XPATH_MESSAGES.len() - 1) as c_int
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::tests::lock;
    use std::cell::RefCell;

    thread_local! {
        /// What the fake handler received: `(errctx as usize, text)` per call.
        static CALLS: RefCell<Vec<(usize, String)>> = const { RefCell::new(Vec::new()) };
    }

    /// A stand-in for the host's handler: records what a `printf` would write.
    unsafe extern "C" fn fake_handler(ctx: *mut c_void, fmt: *const c_char, mut args: ...) {
        // SAFETY: every caller passes a C string first.
        let fmt = unsafe { std::ffi::CStr::from_ptr(fmt).to_string_lossy().into_owned() };
        let mut text = String::new();
        let mut rest = fmt.chars();
        while let Some(c) = rest.next() {
            if c != '%' {
                text.push(c);
                continue;
            }
            // SAFETY: the arguments are the ones the conversions name.
            match rest.next() {
                Some('s') => unsafe {
                    let arg = std::ffi::CStr::from_ptr(args.next_arg::<*const c_char>());
                    text += &arg.to_string_lossy();
                },
                Some('d') => text += &unsafe { args.next_arg::<c_int>() }.to_string(),
                other => {
                    assert_eq!(other, Some('%'));
                    text.push('%');
                }
            }
        }
        CALLS.with(|c| c.borrow_mut().push((ctx as usize, text)));
    }

    /// The calls `run` makes to the handler.
    fn calls_of(run: impl FnOnce()) -> Vec<String> {
        CALLS.with(|c| c.borrow_mut().clear());
        run();
        CALLS.with(|c| c.borrow_mut().drain(..).map(|(_, text)| text).collect())
    }

    #[test]
    fn a_place_is_taken_apart_from_its_end() {
        let parts = |row| {
            Place::parse(row).map(|p| {
                let text = |s: &[u8]| String::from_utf8_lossy(s).into_owned();
                (text(p.kind), p.file.map(text), p.line, p.name.map(text))
            })
        };
        let some = |s: &str| Some(s.to_string());
        let run = "runtime error".to_string();
        assert_eq!(
            parts("runtime error: file a line 3 element b.xsl line 7 element value-of"),
            Some((
                run.clone(),
                some("a line 3 element b.xsl"),
                Some(7),
                some("value-of")
            ))
        );
        assert_eq!(
            parts("runtime error: file a.xsl element t"),
            Some((run.clone(), some("a.xsl"), None, some("t")))
        );
        assert_eq!(
            parts("runtime error: file a.xsl line 2"),
            Some((run.clone(), some("a.xsl"), Some(2), None))
        );
        assert_eq!(
            parts("runtime error: element t"),
            Some((run.clone(), None, None, some("t")))
        );
        assert_eq!(parts("runtime error"), Some((run, None, None, None)));
        assert_eq!(parts("runtime errors are bad"), None);
        assert_eq!(parts("select is missing"), None);
    }

    #[test]
    fn a_place_reaches_the_handler_in_one_call() {
        let call = |row| {
            calls_of(|| {
                let place = Place::parse(row).expect("a place");
                // SAFETY: the handler is a function of this module.
                unsafe { place.call(fake_ptr(), core::ptr::null_mut()) };
            })
        };
        assert_eq!(
            call("error: file a.xsl line 2 element t"),
            ["error: file a.xsl line 2 element t\n"]
        );
        assert_eq!(call("error: file a.xsl"), ["error: file a.xsl\n"]);
        assert_eq!(call("error"), ["error\n"]);
    }

    #[test]
    fn a_direct_message_keeps_its_percent_signs() {
        let call = |text| {
            // SAFETY: the handler is a function of this module.
            calls_of(|| unsafe { call_direct(fake_ptr(), core::ptr::null_mut(), text) })
        };
        assert_eq!(call("50% of %s\n"), ["50% of %s\n"]);
        assert_eq!(
            call("p:x : no namespace bound to prefix p\n"),
            ["p:x : no namespace bound to prefix p\n"]
        );
        assert_eq!(
            call("Found a top-level element x with null namespace URI\n"),
            ["Found a top-level element x with null namespace URI\n"]
        );
    }

    #[test]
    fn a_bare_line_reaches_the_generic_handler_and_not_the_contexts() {
        let _held = lock();
        let (pump, end) = crate::pump::Pump::new();
        pump.set_inline();
        // SAFETY: the handler is a function of this module; the reset follows.
        unsafe { set_generic_error_func(core::ptr::null_mut(), fake_ptr()) };
        CALLS.with(|c| c.borrow_mut().clear());
        build_bare_sink(0, Arc::new(end))(BareLine::Libxslt("100% plain\n"));
        // SAFETY: as above.
        unsafe { set_generic_error_func(core::ptr::null_mut(), core::ptr::null_mut()) };
        CALLS.with(|c| assert_eq!(*c.borrow(), [(0, "100% plain\n".to_string())]));
    }

    #[test]
    fn a_message_finds_its_error_code() {
        let code = |text| XPATH_MESSAGES.iter().position(|t| *t == text);
        assert_eq!(code("Invalid type"), Some(11));
        assert_eq!(code("Stack usage error"), Some(23));
        assert_eq!(code("Recursion limit exceeded"), Some(26));
    }

    fn fake_ptr() -> *mut c_void {
        fake_handler as *mut c_void
    }

    #[test]
    fn the_generic_setter_stores_both_symbols() {
        let _guard = lock();
        // xsltutils.c:605-609 — the context first, then the handler; a NULL
        // handler stores the default function.
        let ctx = 0x1234 as *mut c_void;
        // SAFETY: the symbols are process globals; the values are ours.
        unsafe { set_generic_error_func(ctx, fake_ptr()) };
        let (handler, stored_ctx) = generic_pair();
        assert_eq!(handler, fake_ptr());
        assert_eq!(stored_ctx, ctx);
        // SAFETY: reset to NULL for the next test on this thread.
        unsafe { set_generic_error_func(core::ptr::null_mut(), core::ptr::null_mut()) };
        let restored = generic_pair().0;
        assert!(!restored.is_null() && restored != fake_ptr());
    }

    #[test]
    fn the_sink_calls_the_generic_handler_with_s_and_the_text() {
        let _guard = lock();
        // No transform context (ctxt_ptr 0): the selection falls to the generic
        // symbols, and the call carries ("%s", text) — the third argument IS
        // the finished text, the format is never it.
        CALLS.with(|c| c.borrow_mut().clear());
        // SAFETY: install the fake handler as the generic one.
        unsafe { set_generic_error_func(0x5678 as *mut c_void, fake_ptr()) };
        let sink = build_error_sink(0);
        sink(LogCall::Text("hello x"));
        let got = CALLS.with(|c| c.borrow().clone());
        assert_eq!(got, vec![(0x5678usize, "hello x".to_string())]);
        // SAFETY: reset.
        unsafe { set_generic_error_func(core::ptr::null_mut(), core::ptr::null_mut()) };
    }

    #[test]
    fn the_context_handler_wins_over_the_generic_one() {
        let _guard = lock();
        // xsltutils.c:773-776 / :501-504 — with `ctxt->error` set, BOTH roads
        // route through it and its `errctx`, never the generic symbols.
        CALLS.with(|c| c.borrow_mut().clear());
        // SAFETY: install DIFFERENT handlers so the winner is observable.
        unsafe {
            set_generic_error_func(0x1111 as *mut c_void, fake_ptr());
        }
        // A zeroed mirror context is valid (every field a NULL pointer or 0).
        let mut ctxt: XsltTransformContext = unsafe { core::mem::zeroed() };
        // SAFETY: `ctxt` is live on this frame; the fields are the mirror's own.
        unsafe {
            set_transform_error_func(&mut ctxt, 0x2222 as *mut c_void, fake_ptr());
        }
        let sink = build_error_sink(&raw const ctxt as usize);
        sink(LogCall::Place("runtime error: element o"));
        let got = CALLS.with(|c| c.borrow().clone());
        assert_eq!(
            got,
            vec![(0x2222usize, "runtime error: element o\n".to_string())]
        );
        // SAFETY: reset both stores.
        unsafe {
            set_generic_error_func(core::ptr::null_mut(), core::ptr::null_mut());
            set_transform_error_func(
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
            );
        }
    }

    #[test]
    fn the_compile_road_appends_the_newline_per_line() {
        let _guard = lock();
        // ONE call per line, each gaining the `\n` the C's format strings carry
        // (xsltutils.c:716-727, :782) — and the GENERIC handler only (no ctxt
        // at compile time, :766-777).
        CALLS.with(|c| c.borrow_mut().clear());
        // SAFETY: install the fake handler as the generic one.
        unsafe { set_generic_error_func(0x3333 as *mut c_void, fake_ptr()) };
        let lines = vec![
            "error".to_string(),
            "xsltCompileStepPattern : ']' expected".to_string(),
        ];
        route_compile_lines(&lines);
        let got = CALLS.with(|c| c.borrow().clone());
        assert_eq!(
            got,
            vec![
                (0x3333usize, "error\n".to_string()),
                (
                    0x3333usize,
                    "xsltCompileStepPattern : ']' expected\n".to_string()
                ),
            ]
        );
        // SAFETY: reset.
        unsafe { set_generic_error_func(core::ptr::null_mut(), core::ptr::null_mut()) };
    }

    #[test]
    fn a_null_transform_context_is_answered_silently() {
        let _guard = lock();
        // xsltutils.c:746 would dereference NULL — we answer silently instead
        // (the recorded safe divergence); the generic symbols stay untouched.
        // SAFETY: NULL is the contract's silent arm.
        unsafe { set_transform_error_func(core::ptr::null_mut(), 0x9 as *mut c_void, fake_ptr()) };
        assert_ne!(generic_pair().0, fake_ptr());
    }

    #[test]
    fn a_host_error_prints_its_place_and_text_and_marks_the_run() {
        let _guard = lock();
        CALLS.with(|c| c.borrow_mut().clear());
        // SAFETY: a zeroed context and node are valid; both live on this frame.
        unsafe {
            let mut ctxt: XsltTransformContext = core::mem::zeroed();
            set_transform_error_func(&mut ctxt, 0x7 as *mut c_void, fake_ptr());
            let mut inst: XmlNode = core::mem::zeroed();
            inst.type_ = crate::libxml2::XML_ELEMENT_NODE;
            inst.name = c"value-of".as_ptr().cast();
            ctxt.inst = &raw mut inst;
            let none = core::ptr::null_mut();
            transform_error(&mut ctxt, core::ptr::null_mut(), none, b"100%s\n");
            assert_eq!(ctxt.state, XSLT_STATE_ERROR);
        }
        let texts: Vec<String> = CALLS.with(|c| c.borrow().iter().map(|x| x.1.clone()).collect());
        assert_eq!(texts, ["runtime error: element value-of\n", "100%s\n"]);
    }
}
