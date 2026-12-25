//! The elements of a document by their names.
//!
//! libxml2 walks through the whole document for `preceding::table`, for `<xsl:number level="any"/>` and for most uses of
//! `//`, each time anew. In a long document the same few names are asked for again and again, so after some walks the
//! elements are listed by name, and only those with the right name are looked at.

use super::*;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

/// So many questions are answered with a walk, because making the lists takes about as long as one.
const WALKS: u32 = 4;

/// The lists of one document, made when they are worth it.
#[derive(Default)]
pub(super) struct ElementNames {
    /// How many nodes there were when the document was complete. 0 while it can still change.
    complete: usize,
    asked: AtomicU32,
    /// The places of the elements in document order. None when the places don't have that order.
    lists: OnceLock<Option<HashMap<String, Vec<u32>>>>,
}

impl Clone for ElementNames {
    /// Empty: a copy may be changed.
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl Document {
    /// Say that the document will not change any more, so that lists of its elements stay true.
    pub(crate) fn complete(&mut self) {
        self.names = ElementNames {
            complete: self.nodes.len(),
            ..ElementNames::default()
        };
    }

    /// The document changes after all.
    pub(super) fn changes(&mut self) {
        self.names.complete = 0;
    }

    /// The elements called `name`, in document order. None when only a walk can tell.
    pub(super) fn listed_elements(&self, name: &str) -> Option<&[u32]> {
        let names = &self.names;
        if names.complete != self.nodes.len() || !self.arena_in_doc_order {
            return None;
        }
        let lists = match names.lists.get() {
            Some(lists) => lists,
            None if names.asked.fetch_add(1, Ordering::Relaxed) < WALKS => return None,
            None => names.lists.get_or_init(|| self.list_elements()),
        };
        Some(lists.as_ref()?.get(name).map_or(&[], Vec::as_slice))
    }

    fn list_elements(&self) -> Option<HashMap<String, Vec<u32>>> {
        let mut lists: HashMap<String, Vec<u32>> = HashMap::new();
        let mut last = 0;
        let mut left = vec![self.root()];
        while let Some(node) = left.pop() {
            let data = self.get(node);
            left.extend(data.children.iter().rev());
            if data.kind != NodeKind::Element {
                continue;
            }
            if node.node <= last {
                return None;
            }
            last = node.node;
            match lists.get_mut(&data.name) {
                Some(list) => list.push(last),
                None => {
                    lists.insert(data.name.clone(), vec![last]);
                }
            }
        }
        Some(lists)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document() -> Document {
        let mut doc = Document::new();
        let a = doc.new_element(doc.root(), "a");
        for name in ["b", "c", "b"] {
            let child = doc.new_element(a, name);
            doc.new_element(child, "d");
        }
        doc
    }

    #[test]
    fn a_complete_document_lists_its_elements_after_some_walks() {
        let mut doc = document();
        assert_eq!((0..9).find_map(|_| doc.listed_elements("b")), None);
        doc.complete();
        let walks = (0..9).filter(|_| doc.listed_elements("b").is_none());
        assert_eq!(walks.count(), WALKS as usize);
        let names = |list: Option<&[u32]>| {
            let name = |&n: &u32| doc.nodes[n as usize].name.clone();
            list.unwrap().iter().map(name).collect::<String>()
        };
        assert_eq!(names(doc.listed_elements("b")), "bb");
        assert_eq!(names(doc.listed_elements("d")), "ddd");
        assert_eq!(doc.listed_elements("x"), Some(&[][..]));
        assert_eq!(doc.clone().listed_elements("b"), None);
    }

    #[test]
    fn the_lists_find_what_a_walk_finds() {
        use safexslt_xpath::eval::{Context, Evaluator, MapResolver};
        let inputs = [
            "<a><b/><b><c>t<b x='1'/></c><a/></b>u<c><b/>v<a><b>w</b></a></c><!--n--><b/></a>",
            "<!--n--><a><b><b/><b><b/></b></b></a><?p?>",
            "<a/><!--n-->",
            "<b><c/><a><b/></a></b><?p?>",
        ];
        let axes = ["preceding", "descendant", "descendant-or-self"];
        let steps = [
            "a",
            "b",
            "c",
            "x",
            "b[1]",
            "b[2]",
            "b[last()]",
            "b[position() < 3]",
        ];
        let prefixes = MapResolver::default();
        let mut found = 0;
        for input in inputs {
            let walked = crate::parse::parser::parse(input.as_bytes()).unwrap();
            let mut listed = walked.clone();
            listed.complete();
            assert!((0..9).any(|_| listed.listed_elements("b").is_some()));
            for (axis, step) in axes.iter().flat_map(|a| steps.iter().map(move |s| (a, s))) {
                let expr = safexslt_xpath::parser::parse(&format!("{axis}::{step}")).unwrap();
                for node in 0..walked.nodes.len() as u32 {
                    let node = NodeRef::new(walked.doc_id, node);
                    let ask = |doc: &Document| {
                        let answer =
                            Evaluator::new(doc, &prefixes).eval(&expr, &Context::top(node));
                        format!("{answer:?}")
                    };
                    let answer = ask(&walked);
                    found += usize::from(answer.contains("node"));
                    assert_eq!(
                        ask(&listed),
                        answer,
                        "{axis}::{step} from {node:?} in {input}"
                    );
                }
            }
        }
        assert!(found > 100, "{found}");
    }

    #[test]
    fn numbers_count_the_same_with_lists() {
        use crate::numbers::get_any_level;
        let input = b"<a><b/><c><b x='1'>t</b><a><b/></a></c><b><c/></b><!--n--><c><b/></c></a>";
        let walked = crate::parse::parser::parse(input).unwrap();
        let mut listed = walked.clone();
        listed.complete();
        assert!((0..9).any(|_| listed.listed_elements("b").is_some()));
        let pattern = |text| {
            let compiled =
                crate::pattern::compile_pattern(text, &walked, walked.root(), true, None);
            compiled.unwrap().unwrap()
        };
        let patterns = ["b", "b|c", "c/b", "*", "a//b", "comment()", "x"].map(pattern);
        let options = || std::iter::once(None).chain(patterns.iter().map(|p| Some(&p[..])));
        for node in 0..walked.nodes.len() as u32 {
            let node = NodeRef::new(walked.doc_id, node);
            for (count, from) in options().flat_map(|c| options().map(move |f| (c, f))) {
                let ask = |doc: &Document| get_any_level(doc, node, count, from, None, 1, 1);
                assert_eq!(
                    ask(&listed).unwrap(),
                    ask(&walked).unwrap(),
                    "{node:?} {count:?} {from:?}"
                );
            }
        }
    }

    #[test]
    fn every_change_ends_the_lists() {
        let changes: [fn(&mut Document); 4] = [
            |doc| {
                doc.new_element(doc.root(), "b");
            },
            |doc| doc.unlink(NodeRef::new(doc.doc_id, 3)),
            |doc| doc.get_mut(NodeRef::new(doc.doc_id, 3)).name = "x".to_string(),
            |doc| doc.reset(),
        ];
        for change in changes {
            let mut doc = document();
            doc.complete();
            assert!((0..9).any(|_| doc.listed_elements("b").is_some()));
            change(&mut doc);
            assert!((0..9).all(|_| doc.listed_elements("b").is_none()));
        }
    }
}
