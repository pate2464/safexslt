//! What the capi_* targets share: our C functions, called as a C program calls them.
//! Input = stylesheet, one NUL byte, document, and for `capi_params` one more NUL byte and the parameters.
#![allow(dead_code)]
use std::ffi::{CString, c_char, c_int, c_void};
use std::sync::Once;

use safexslt::parse::{XSLT_PARSE_OPTIONS, parse_at};
use xslt::copyout::copy_out;
use xslt::libxml2::{XmlDoc, XmlNode, xmlFree, xmlFreeDoc};
use xslt::libxslt::{XsltStylesheet, XsltTransformContext};

unsafe extern "C" {
    static mut xsltMaxDepth: c_int;
    static mut xsltMaxVars: c_int;
    fn xsltInit();
    fn xsltParseStylesheetDoc(doc: *mut XmlDoc) -> *mut XsltStylesheet;
    fn xsltFreeStylesheet(style: *mut XsltStylesheet);
    fn xsltNewTransformContext(style: *mut XsltStylesheet, doc: *mut XmlDoc) -> *mut XsltTransformContext;
    fn xsltFreeTransformContext(ctxt: *mut XsltTransformContext);
    fn xsltApplyStylesheet(style: *mut XsltStylesheet, doc: *mut XmlDoc, params: *const *const c_char) -> *mut XmlDoc;
    fn xsltApplyStylesheetUser(
        style: *mut XsltStylesheet, doc: *mut XmlDoc, params: *const *const c_char, output: *const c_char,
        profile: *mut c_void, ctxt: *mut XsltTransformContext,
    ) -> *mut XmlDoc;
    fn xsltSaveResultToString(text: *mut *mut u8, len: *mut c_int, result: *mut XmlDoc, style: *mut XsltStylesheet) -> c_int;
    fn xsltNewSecurityPrefs() -> *mut c_void;
    fn xsltFreeSecurityPrefs(sec: *mut c_void);
    fn xsltSetSecurityPrefs(sec: *mut c_void, option: c_int, check: unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_char) -> c_int) -> c_int;
    fn xsltSetDefaultSecurityPrefs(sec: *mut c_void);
    fn xsltSetCtxtSecurityPrefs(sec: *mut c_void, ctxt: *mut XsltTransformContext) -> c_int;
    fn xsltSecurityForbid(sec: *mut c_void, ctxt: *mut c_void, value: *const c_char) -> c_int;
    fn xsltSecurityAllow(sec: *mut c_void, ctxt: *mut c_void, value: *const c_char) -> c_int;
    fn xsltRegisterExtModuleFunction(name: *const u8, uri: *const u8, function: unsafe extern "C" fn(*mut c_void, c_int)) -> c_int;
    fn xsltRegisterExtElement(
        ctxt: *mut XsltTransformContext, name: *const u8, uri: *const u8,
        function: unsafe extern "C" fn(*mut XsltTransformContext, *mut XmlNode, *mut XmlNode, *mut c_void),
    ) -> c_int;
}

// Of libxml2, as an extension function or element uses it.
unsafe extern "C" {
    fn valuePop(ctxt: *mut c_void) -> *mut c_void;
    fn valuePush(ctxt: *mut c_void, value: *mut c_void) -> c_int;
    fn xmlXPathFreeObject(value: *mut c_void);
    fn xmlXPathNewCString(text: *const c_char) -> *mut c_void;
    fn xmlFreeNode(node: *mut XmlNode);
    fn xmlNewComment(text: *const u8) -> *mut XmlNode;
    fn xmlAddChild(parent: *mut XmlNode, child: *mut XmlNode) -> *mut XmlNode;
    fn xmlSetExternalEntityLoader(loader: unsafe extern "C" fn(*const c_char, *const c_char, *mut c_void) -> *mut c_void);
    fn xmlNoNetExternalEntityLoader(url: *const c_char, id: *const c_char, ctxt: *mut c_void) -> *mut c_void;
}

/// The three parts of the input. A missing document is a small one.
pub fn parts(data: &[u8]) -> (&[u8], &[u8], &[u8]) {
    let mut parts = data.splitn(3, |b| *b == 0);
    let style = parts.next().unwrap_or_default();
    let doc = parts.next().filter(|d| !d.is_empty()).unwrap_or(b"<doc><a>1</a></doc>");
    (style, doc, parts.next().unwrap_or_default())
}

/// No network, no files written, and a recursion ends early.
fn prepare() {
    static ONCE: Once = Once::new();
    // SAFETY: called once, before anything else of the library.
    ONCE.call_once(|| unsafe {
        xsltInit();
        xmlSetExternalEntityLoader(xmlNoNetExternalEntityLoader);
        xsltMaxDepth = 200;
        xsltMaxVars = 2000;
        let sec = xsltNewSecurityPrefs();
        for option in 2..=5 {
            // XSLT_SECPREF_WRITE_FILE, _CREATE_DIRECTORY, _READ_NETWORK, _WRITE_NETWORK
            xsltSetSecurityPrefs(sec, option, xsltSecurityForbid);
        }
        xsltSetDefaultSecurityPrefs(sec);
        xsltRegisterExtModuleFunction(c"last".as_ptr().cast(), c"urn:fuzz".as_ptr().cast(), last);
    });
}

/// `f:last(a, b, ...)`: its last argument.
unsafe extern "C" fn last(ctxt: *mut c_void, nargs: c_int) {
    // SAFETY: libxml2 pushed `nargs` values.
    unsafe {
        let value = if nargs > 0 { valuePop(ctxt) } else { xmlXPathNewCString(c"none".as_ptr()) };
        for _ in 1..nargs {
            xmlXPathFreeObject(valuePop(ctxt));
        }
        valuePush(ctxt, value);
    }
}

/// `<f:mark/>`: a comment in the result.
unsafe extern "C" fn mark(ctxt: *mut XsltTransformContext, _node: *mut XmlNode, _inst: *mut XmlNode, _comp: *mut c_void) {
    // SAFETY: the context is the running one.
    unsafe {
        let comment = xmlNewComment(c"mark".as_ptr().cast());
        if xmlAddChild((*ctxt).insert, comment).is_null() {
            xmlFreeNode(comment);
        }
    }
}

/// A document of the host program, made without libxml2's parser.
fn host_doc(bytes: &[u8], url: &str) -> *mut XmlDoc {
    let Ok(doc) = parse_at(bytes, Some(url), XSLT_PARSE_OPTIONS) else { return std::ptr::null_mut() };
    // SAFETY: the copy is a document of its own.
    unsafe { copy_out(&doc, None) }.map_or(std::ptr::null_mut(), |copy| copy.doc())
}

/// Compile, transform, save and free everything. With parameters the transform gets a context of the host's making.
pub fn run(style: &[u8], doc: &[u8], params: Option<&[u8]>) {
    prepare();
    // SAFETY: every pointer is live where it is used and is freed once.
    unsafe {
        let style_doc = host_doc(style, "style.xsl");
        if style_doc.is_null() {
            return;
        }
        let style = xsltParseStylesheetDoc(style_doc);
        if style.is_null() {
            xmlFreeDoc(style_doc);
            return;
        }
        let doc = host_doc(doc, "input.xml");
        if !doc.is_null() {
            let result = match params {
                None => xsltApplyStylesheet(style, doc, std::ptr::null()),
                Some(params) => with_params(style, doc, params),
            };
            if !result.is_null() {
                let (mut text, mut len) = (std::ptr::null_mut(), 0);
                if xsltSaveResultToString(&mut text, &mut len, result, style) == 0 && !text.is_null() {
                    assert_eq!(*text.add(len as usize), 0);
                    xmlFree(text.cast());
                }
                xmlFreeDoc(result);
            }
            xmlFreeDoc(doc);
        }
        xsltFreeStylesheet(style);
    }
}

/// The first byte chooses the security preferences; then name, NUL, value, NUL, ...
unsafe fn with_params(style: *mut XsltStylesheet, doc: *mut XmlDoc, input: &[u8]) -> *mut XmlDoc {
    let (bits, rest) = input.split_first().map_or((0, &b"p\0'x'\0q\01+1"[..]), |(bits, rest)| (*bits, rest));
    let texts: Vec<CString> = rest.split(|b| *b == 0).take(16).map(|t| CString::new(t).expect("split at NUL")).collect();
    let mut params: Vec<*const c_char> = texts.iter().map(|t| t.as_ptr()).collect();
    params.truncate(params.len() & !1);
    params.push(std::ptr::null());
    // SAFETY: the caller's pointers are live; the context and the preferences are freed here.
    unsafe {
        let ctxt = xsltNewTransformContext(style, doc);
        if ctxt.is_null() {
            return std::ptr::null_mut();
        }
        let sec = xsltNewSecurityPrefs();
        // Reading files may be allowed or not; the rest never is.
        xsltSetSecurityPrefs(sec, 1, if bits & 1 == 0 { xsltSecurityAllow } else { xsltSecurityForbid });
        for option in 2..=5 {
            xsltSetSecurityPrefs(sec, option, xsltSecurityForbid);
        }
        xsltSetCtxtSecurityPrefs(sec, ctxt);
        xsltRegisterExtElement(ctxt, c"mark".as_ptr().cast(), c"urn:fuzz".as_ptr().cast(), mark);
        let result = xsltApplyStylesheetUser(style, doc, params.as_ptr(), std::ptr::null(), std::ptr::null_mut(), ctxt);
        xsltFreeTransformContext(ctxt);
        xsltFreeSecurityPrefs(sec);
        result
    }
}
