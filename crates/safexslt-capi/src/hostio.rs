//! Reading and writing files the way the host program has it done.
//!
//! In C every load of libxslt ends in libxml2's `xmlLoadExternalEntity`, where a program
//! can put a function of its own (`xmlSetExternalEntityLoader`), register callbacks for a
//! scheme (`xmlRegisterInputCallbacks`) or replace the opening of files altogether. Such a
//! function may serve files from memory, or refuse them for safety, so the engine must not
//! open anything behind its back. The reader here asks libxml2 for the opened input and
//! takes the bytes out of it; parsing them stays the engine's work. Result documents go the
//! same way through `xmlOutputBufferCreateFilename`.

use safexslt::locks::LockAnyway;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::{Arc, Mutex};

use safexslt::parse::parser::{ResourceReader, ResultWriter, install_resource_reader};

use crate::libxml2::{
    XmlParserInput, xmlCtxtUseOptions, xmlFreeInputStream, xmlFreeParserCtxt,
    xmlLoadExternalEntity, xmlNewParserCtxt, xmlOutputBufferClose, xmlOutputBufferCreateFile,
    xmlOutputBufferCreateFilename, xmlOutputBufferWrite,
};
use crate::pump::PumpEnd;

/// `XML_PARSE_NONET` (parser.h:1125).
const XML_PARSE_NONET: c_int = 1 << 11;

/// How much one call of a read callback is asked for.
const CHUNK: usize = 16 * 1024;

/// The reader for the thread the host itself runs on, installed until this value is dropped.
pub(crate) struct Installed {
    before: Option<ResourceReader>,
}

impl Installed {
    /// Let every load of this thread go through libxml2.
    pub(crate) fn here() -> Installed {
        Installed {
            before: install_resource_reader(Some(Arc::new(read))),
        }
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        install_resource_reader(self.before.take());
    }
}

/// The reader for a run on its own thread: the host's functions are called on the host's.
pub(crate) fn through(pump: Arc<PumpEnd>) -> ResourceReader {
    Arc::new(move |uri: &str, id: Option<&str>, nonet: bool| {
        let answer = Arc::new(Mutex::new(None));
        let slot = Arc::clone(&answer);
        let (uri, id) = (uri.to_owned(), id.map(str::to_owned));
        pump.dispatch(Box::new(move || {
            *slot.lock_anyway() = read(&uri, id.as_deref(), nonet);
        }));
        answer.lock_anyway().take()
    })
}

/// The writer for the result documents of a run on its own thread.
pub(crate) fn writer_through(pump: Arc<PumpEnd>) -> ResultWriter {
    Arc::new(move |uri: &str, bytes: &[u8]| {
        let answer = Arc::new(Mutex::new(false));
        let slot = Arc::clone(&answer);
        let (uri, bytes) = (uri.to_owned(), bytes.to_vec());
        pump.dispatch(Box::new(move || {
            *slot.lock_anyway() = write(&uri, &bytes);
        }));
        *answer.lock_anyway()
    })
}

/// Store `bytes` under `uri` with libxml2 (`xsltSaveResultToFilename`, xsltutils.c:1740-1767).
/// The bytes have their encoding already.
fn write(uri: &str, bytes: &[u8]) -> bool {
    let Ok(name) = CString::new(uri) else {
        return false;
    };
    // SAFETY: the name and the bytes outlive the calls, and closing releases the buffer.
    unsafe {
        let buf = xmlOutputBufferCreateFilename(name.as_ptr(), core::ptr::null_mut(), 0);
        if buf.is_null() {
            return false;
        }
        for piece in bytes.chunks(CHUNK) {
            // As in C, only closing tells whether everything was stored.
            xmlOutputBufferWrite(buf, piece.len() as c_int, piece.as_ptr().cast::<c_char>());
        }
        xmlOutputBufferClose(buf) >= 0
    }
}

/// Open `uri` with libxml2 and read it to its end: the name the input carries, and its
/// bytes. libxml2 reports what cannot be opened.
fn read(uri: &str, id: Option<&str>, nonet: bool) -> Option<(String, Vec<u8>)> {
    let name = CString::new(uri).ok()?;
    let id = id.and_then(|id| CString::new(id).ok());
    let id = id.as_ref().map_or(core::ptr::null(), |id| id.as_ptr());
    // SAFETY: the strings outlive the calls; the context and the input are made and
    // released here.
    unsafe {
        // documents.c:74-85: the loader functions read the options of a parser context.
        let ctxt = xmlNewParserCtxt();
        if ctxt.is_null() {
            return None;
        }
        let nonet = if nonet { XML_PARSE_NONET } else { 0 };
        xmlCtxtUseOptions(ctxt, crate::context::XSLT_PARSE_OPTIONS | nonet);
        let input = xmlLoadExternalEntity(name.as_ptr(), id, ctxt);
        let answer = (!input.is_null()).then(|| {
            let bytes = drain(input);
            let name = (*input).filename;
            let name = if name.is_null() {
                uri.to_owned()
            } else {
                CStr::from_ptr(name).to_string_lossy().into_owned()
            };
            xmlFreeInputStream(input);
            (name, bytes)
        });
        xmlFreeParserCtxt(ctxt);
        answer
    }
}

/// What an input holds already, and all its source still has.
///
/// # Safety
///
/// `input` is a live input no parser has touched.
unsafe fn drain(input: *mut XmlParserInput) -> Vec<u8> {
    // SAFETY: the contract above; `cur..end` is the input's own memory, and a callback
    // writes at most the length it is given.
    unsafe {
        let (cur, end) = ((*input).cur, (*input).end);
        let mut bytes = if cur.is_null() || end <= cur {
            Vec::new()
        } else {
            core::slice::from_raw_parts(cur, end.offset_from(cur) as usize).to_vec()
        };
        let buf = (*input).buf;
        if buf.is_null() {
            return bytes;
        }
        let Some(callback) = (*buf).readcallback else {
            return bytes;
        };
        let mut chunk = vec![0u8; CHUNK];
        loop {
            let got = callback(
                (*buf).context,
                chunk.as_mut_ptr().cast::<c_char>(),
                CHUNK as c_int,
            );
            // Zero is the end and a negative number an error; both end the document.
            match usize::try_from(got) {
                Ok(got) if got > 0 => bytes.extend_from_slice(&chunk[..got.min(CHUNK)]),
                _ => return bytes,
            }
        }
    }
}

/// `xmlInputReadCallback` (xmlIO.h:54).
pub type ReadCallback = unsafe extern "C" fn(*mut c_void, *mut c_char, c_int) -> c_int;

/// Write bytes to the host's `FILE *`, or to standard output if it is NULL. libxml2 does it, which shares the
/// host's C runtime.
///
/// # Safety
///
/// `file` is NULL or a live `FILE *`; it stays open.
pub(crate) unsafe fn write_file(file: *mut c_void, text: &[u8]) {
    // SAFETY: the contract above; closing the buffer flushes the stream and keeps it.
    unsafe {
        let buf = if file.is_null() {
            xmlOutputBufferCreateFilename(c"-".as_ptr(), core::ptr::null_mut(), 0)
        } else {
            xmlOutputBufferCreateFile(file, core::ptr::null_mut())
        };
        if !buf.is_null() {
            let len = c_int::try_from(text.len()).unwrap_or(c_int::MAX);
            xmlOutputBufferWrite(buf, len, text.as_ptr().cast::<c_char>());
            xmlOutputBufferClose(buf);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_read_through_libxml2() {
        let _guard = crate::apply::tests::lock();
        let path = std::env::temp_dir().join(format!("safexslt-hostio-{}.txt", std::process::id()));
        // More than one chunk, so the callback has to be called again.
        let text = "0123456789".repeat(CHUNK / 5);
        std::fs::write(&path, &text).unwrap();
        let uri = path.to_str().unwrap().replace('\\', "/");
        let (_, bytes) = read(&uri, None, false).expect("the file opens");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(bytes, text.as_bytes());
    }

    #[test]
    fn the_reader_before_comes_back() {
        let _guard = crate::apply::tests::lock();
        let outer = Installed::here();
        drop(Installed::here());
        assert!(outer.before.is_none());
        assert!(install_resource_reader(None).is_some());
    }
}
