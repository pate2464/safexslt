//! Reading the files of a stylesheet before their turn.
//!
//! DocBook and its relatives include dozens of files, and parsing them takes most of a run. The parse of one doesn't
//! depend on the others, so other threads do some of it while this one puts the stylesheet together, in the usual order
//! and with the usual messages. What they have is only taken when it is what this thread would get: the same name, the
//! same bytes and a parse without a word on the error stream.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex};

use super::*;
use crate::locks::LockAnyway;
use crate::parse::XSLT_PARSE_OPTIONS;
use crate::parse::parser::{build_uri, is_regular_file, parse_at, read_local};

/// Threads that help. On Windows the memory of the command has one lock, and more threads only wait for it.
const HELPERS: usize = if cfg!(windows) { 1 } else { 3 };

/// So many files have to wait before it is worth starting threads.
const ENOUGH: usize = 6;

thread_local! {
    /// What this thread has asked for; None when it does everything itself.
    static AHEAD: RefCell<Option<Arc<Ahead>>> = const { RefCell::new(None) };
}

#[derive(Default)]
struct Ahead {
    files: Mutex<Files>,
    finished: Condvar,
}

#[derive(Default)]
struct Files {
    /// The names that nobody has begun with.
    waiting: VecDeque<String>,
    /// The files that somebody has begun with: None as long as they aren't finished.
    begun: HashMap<String, Option<Parsed>>,
    /// The threads at work.
    helpers: usize,
}

/// A file with its parse, or None when this didn't go smoothly.
type Parsed = Option<(Vec<u8>, Document)>;

/// Reads files ahead on this thread until it is dropped.
#[doc(hidden)]
pub struct ReadAhead(());

impl ReadAhead {
    /// Begin, if there is more than one processor.
    pub fn start() -> Self {
        let several = std::thread::available_parallelism().is_ok_and(|n| n.get() > 1);
        AHEAD.set(several.then(Arc::default));
        ReadAhead(())
    }
}

impl Drop for ReadAhead {
    fn drop(&mut self) {
        if let Some(ahead) = AHEAD.take() {
            ahead.files.lock_anyway().waiting.clear();
        }
    }
}

/// Have the files read that `doc` imports and includes.
pub(super) fn expect(doc: &Document, root: NodeId) {
    // With --load-trace each file has a line, also those that a parse opens.
    let Some(ahead) = AHEAD
        .with_borrow(Clone::clone)
        .filter(|_| !crate::load_trace::load_trace())
    else {
        return;
    };
    let wanted = doc.children(root).iter().filter_map(|&node| {
        let known = matches!(doc.get(node).name.as_str(), "import" | "include");
        let href = plain_attr(doc, node, "href").filter(|_| known && is_xslt_elem(doc, node))?;
        build_uri(href, doc.node_base(node).as_deref()).filter(|uri| uri != "-")
    });
    let mut files = ahead.files.lock_anyway();
    for uri in wanted {
        if !files.begun.contains_key(&uri) && !files.waiting.contains(&uri) {
            files.waiting.push_back(uri);
        }
    }
    if files.waiting.len() < ENOUGH {
        return;
    }
    let globals = crate::capture_run_globals();
    while files.helpers < HELPERS {
        files.helpers += 1;
        let (ahead, globals) = (Arc::clone(&ahead), globals.clone());
        let thread = std::thread::Builder::new().stack_size(crate::TRANSFORM_STACK);
        let started = thread.spawn(move || {
            crate::install_run_globals(&globals);
            ahead.help();
        });
        if started.is_err() {
            // This thread does the work when it gets there.
            files.helpers = HELPERS;
        }
    }
}

/// The parse of the file `name` with these bytes, if it was read ahead.
pub(super) fn take(name: &str, bytes: &[u8]) -> Option<Document> {
    let ahead = AHEAD.with_borrow(Clone::clone)?;
    let mut files = ahead.files.lock_anyway();
    // This thread is as fast as any other.
    files.waiting.retain(|waiting| waiting != name);
    while matches!(files.begun.get(name), Some(None)) {
        files = ahead
            .finished
            .wait(files)
            .unwrap_or_else(|e| e.into_inner());
    }
    let (read, document) = files.begun.remove(name)???;
    (read == bytes).then_some(document)
}

impl Ahead {
    fn help(&self) {
        loop {
            let mut files = self.files.lock_anyway();
            let Some(name) = files.waiting.pop_front() else {
                files.helpers -= 1;
                return;
            };
            files.begun.insert(name.clone(), None);
            drop(files);
            // Nobody may wait for ever when a parse panics.
            let parsed = std::panic::catch_unwind(|| parse(&name)).unwrap_or(None);
            self.files.lock_anyway().begun.insert(name, Some(parsed));
            self.finished.notify_all();
        }
    }
}

fn parse(name: &str) -> Parsed {
    // Reading a pipe would take its text away from the thread that needs it.
    if !is_regular_file(name) {
        return None;
    }
    let bytes = read_local(name)?;
    let (document, text) =
        crate::stderr::capture(|| parse_at(&bytes, Some(name), XSLT_PARSE_OPTIONS));
    let document = document.ok().filter(|_| text.is_empty())?;
    Some((bytes, document))
}

#[cfg(test)]
mod tests {
    use super::*;

    const XSL: &str = r#"xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="1.0""#;

    /// A folder with a stylesheet that includes twelve files; the last one is `last`.
    fn folder(name: &str, last: &str) -> (std::path::PathBuf, String) {
        let folder =
            std::env::temp_dir().join(format!("safexslt-ahead-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut includes = String::new();
        for i in 0..12 {
            let text =
                format!("<xsl:stylesheet {XSL}><xsl:template name='t{i}'/></xsl:stylesheet>");
            let text = if i == 11 { last } else { &text };
            std::fs::write(folder.join(format!("f{i}.xsl")), text).unwrap();
            includes += &format!("<xsl:include href='f{i}.xsl'/>");
        }
        let main = format!("<xsl:stylesheet {XSL}>{includes}</xsl:stylesheet>");
        (folder, main)
    }

    fn compile(folder: &std::path::Path, main: &str) -> (bool, Vec<String>) {
        let url = folder.join("main.xsl").to_string_lossy().replace('\\', "/");
        let doc = parse_at(main.as_bytes(), Some(&url), XSLT_PARSE_OPTIONS).unwrap();
        let mut diags = Vec::new();
        let style = Stylesheet::compile_at_with_diags(doc, None, &mut diags, None, None);
        (
            style.is_ok(),
            diags.iter().map(|d| format!("{d:?}")).collect(),
        )
    }

    #[test]
    fn a_stylesheet_is_the_same_when_its_files_are_read_ahead() {
        let good = format!("<xsl:stylesheet {XSL}/>");
        for (name, last, works) in [
            ("good", good.as_str(), true),
            ("broken", "<a><b></a>", false),
        ] {
            let (folder, main) = folder(name, last);
            let alone = compile(&folder, &main);
            let _ahead = ReadAhead::start();
            assert_eq!(compile(&folder, &main), alone);
            assert_eq!(alone.0, works);
            std::fs::remove_dir_all(folder).unwrap();
        }
    }

    #[test]
    fn a_file_is_only_taken_with_the_same_bytes() {
        let (folder, _) = folder("bytes", "<a/>");
        let name = folder.join("f11.xsl").to_string_lossy().replace('\\', "/");
        let _ahead = ReadAhead(());
        for (bytes, found) in [("<a/>", true), ("<b/>", false)] {
            let ahead = Arc::new(Ahead::default());
            AHEAD.set(Some(Arc::clone(&ahead)));
            ahead.files.lock_anyway().waiting.push_back(name.clone());
            ahead.files.lock_anyway().helpers = 1;
            ahead.help();
            assert_eq!(take(&name, bytes.as_bytes()).is_some(), found);
            assert!(take(&name, bytes.as_bytes()).is_none());
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
