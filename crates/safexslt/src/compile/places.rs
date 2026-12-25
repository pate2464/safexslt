//! Where the nodes of the merged tree come from: messages name the file of a node and stand in the order of a walk that
//! reads each file where it is imported or included.

use super::*;

/// One of the documents that the merged tree consists of.
struct Place {
    /// Its first node in the merged tree. The next document starts where it ends.
    start: u32,
    url: Option<String>,
    /// The path of the element that loaded it, empty for the principal.
    loaded_at: Vec<u32>,
}

/// The documents of the merged tree, in the order of their nodes.
pub(super) struct Places(Vec<Place>);

impl Places {
    /// The principal's document, which comes first.
    pub(super) fn new(principal: &Stylesheet) -> Self {
        let mut places = Places(Vec::new());
        places.add(0, principal);
        places
    }

    /// The document of `style` follows, its first node at `start`.
    pub(super) fn add(&mut self, start: u32, style: &Stylesheet) {
        self.0.push(Place {
            start,
            url: style.doc_url.clone(),
            loaded_at: style.loaded_at.clone(),
        });
    }

    /// The index of the document that `node` is from.
    pub(super) fn file_of(&self, node: NodeId) -> usize {
        self.0.partition_point(|place| place.start <= node.node) - 1
    }

    /// The path of the element that loaded the document of `node`.
    pub(super) fn loaded_at(&self, node: NodeId) -> &[u32] {
        &self.0[self.file_of(node)].loaded_at
    }

    /// [`CompileDiag::path`] for a node of the merged tree.
    pub(super) fn path(&self, doc: &Document, node: NodeId) -> Vec<u32> {
        let place = &self.0[self.file_of(node)];
        let mut path = node_path(doc, node);
        if let Some(number) = path.get_mut(1) {
            *number -= place.start;
        }
        [place.loaded_at.as_slice(), &path].concat()
    }

    /// [`diag_at`] for a node of the merged tree.
    pub(super) fn diag(
        &self,
        doc: &Document,
        node: NodeId,
        message: String,
        severity: DiagSeverity,
    ) -> CompileDiag {
        let url = self.0[self.file_of(node)].url.as_deref();
        let mut diag = diag_at_url(doc, url, node, message, severity);
        diag.path = self.path(doc, node);
        diag
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_is_placed_by_the_file_it_is_from() {
        let doc = crate::parse::parser::parse(b"<r><a/><b><c/></b></r>").unwrap();
        let root = doc.children(doc.root())[0];
        let b = doc.children(root)[1];
        let c = doc.children(b)[0];
        let place = |start, url: &str, loaded_at: &[u32]| Place {
            start,
            url: Some(url.to_string()),
            loaded_at: loaded_at.to_vec(),
        };
        // As if the second file began at `c`.
        let places = Places(vec![place(0, "one", &[]), place(c.node, "two", &[4])]);
        assert_eq!((places.file_of(b), places.file_of(c)), (0, 1));
        assert_eq!(places.path(&doc, b), [1]);
        assert_eq!(places.path(&doc, c), [4, 1, 0]);
        assert_eq!(places.loaded_at(c), [4]);
        let diag = places.diag(&doc, c, "text".to_string(), DiagSeverity::Error);
        assert_eq!(diag.file.as_deref(), Some("two"));
        assert_eq!(diag.path, [4, 1, 0]);
    }
}
