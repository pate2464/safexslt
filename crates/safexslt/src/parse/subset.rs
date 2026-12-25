//! What a document says before its root element, kept in order: the XML declaration and the
//! declarations of the DTD. The engine works with the tables in [`super::dtd`]; this record is
//! for a program that wants to see the document as libxml2 would have built it.

use super::dtd::{AttrDefault, AttrType, EntityDecl};
use crate::tree::{Document, NodeId};

/// The XML declaration and the document type of a parsed document.
#[derive(Debug, Clone)]
pub struct Prolog {
    /// The declared version, "1.0" without a declaration.
    pub version: String,
    /// The declared encoding, as written.
    pub encoding: Option<String>,
    /// libxml2's `doc->standalone`: 1 yes, 0 no, -1 no XML declaration, -2 not mentioned in it.
    pub standalone: i32,
    /// The DOCTYPE, if there is one.
    pub doctype: Option<Doctype>,
}

impl Default for Prolog {
    fn default() -> Self {
        Prolog {
            version: "1.0".to_string(),
            encoding: None,
            standalone: -1,
            doctype: None,
        }
    }
}

/// A DOCTYPE with the declarations of both subsets.
#[derive(Debug, Clone, Default)]
pub struct Doctype {
    /// The name of the root element it announces.
    pub name: Option<String>,
    /// How many comments and processing instructions stand before it.
    pub before: usize,
    /// What the internal subset declares, in order.
    pub internal: Vec<Declaration>,
    /// What the external subset declares, in order.
    pub external: Vec<Declaration>,
}

/// One declaration of a DTD, also when an earlier one of the same name wins.
#[derive(Debug, Clone)]
pub enum Declaration {
    /// `<!ELEMENT name content>`
    Element { name: String, content: Content },
    /// One attribute of an `<!ATTLIST>`, its name split at the colon. `value` is the default,
    /// `None` also when libxml2 refuses it.
    Attribute {
        element: String,
        name: String,
        prefix: Option<String>,
        atype: AttrType,
        default: AttrDefault,
        value: Option<String>,
    },
    /// `<!ENTITY>`: `raw` is an internal one's value as written, `system` an external one's id.
    Entity {
        name: String,
        decl: EntityDecl,
        raw: Option<String>,
        system: Option<String>,
    },
    /// `<!NOTATION>`
    Notation {
        name: String,
        public: Option<String>,
        system: Option<String>,
    },
    /// A comment between the declarations, and its line.
    Comment(String, u32),
    /// A processing instruction between the declarations, and its line.
    Pi(String, Option<String>, u32),
}

/// What an element may contain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Empty,
    Any,
    /// `(#PCDATA | ...)`
    Mixed(Particle),
    /// A group of elements.
    Children(Particle),
}

/// A part of a content model with its occurrence mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Particle {
    pub kind: ParticleKind,
    pub occurs: Occurs,
}

/// What a [`Particle`] stands for. A group has two parts or more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParticleKind {
    Pcdata,
    Name(String),
    Sequence(Vec<Particle>),
    Choice(Vec<Particle>),
}

/// How often a [`Particle`] may stand there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Occurs {
    Once,
    /// `?`
    Optional,
    /// `*`
    Any,
    /// `+`
    AtLeastOnce,
}

impl Occurs {
    /// The occurrence a mark stands for; anything else is once.
    pub fn from_mark(mark: Option<char>) -> Self {
        match mark {
            Some('?') => Occurs::Optional,
            Some('*') => Occurs::Any,
            Some('+') => Occurs::AtLeastOnce,
            _ => Occurs::Once,
        }
    }

    fn may_be_absent(self) -> bool {
        matches!(self, Occurs::Optional | Occurs::Any)
    }
}

impl Particle {
    /// A part that stands there once.
    pub fn once(kind: ParticleKind) -> Self {
        Particle {
            kind,
            occurs: Occurs::Once,
        }
    }

    /// The mixed content of `#PCDATA` and these elements.
    pub fn mixed(names: Vec<String>, repeated: bool) -> Self {
        let mut kind = ParticleKind::Pcdata;
        if !names.is_empty() {
            let names = names.into_iter().map(ParticleKind::Name);
            let parts = std::iter::once(kind).chain(names);
            kind = ParticleKind::Choice(parts.map(Particle::once).collect());
        }
        Particle {
            kind,
            occurs: Occurs::from_mark(repeated.then_some('*')),
        }
    }

    /// The group `(parts)mark`. Like libxml2 (parser.c:6427-6484) it simplifies the marks:
    /// `(a | b?)*` is stored as `(a | b)*`, and a group of one part is that part.
    pub fn group(mut parts: Vec<Particle>, choice: bool, mark: Option<char>) -> Option<Self> {
        let several = parts.len() > 1;
        let mut whole = if several {
            Particle::once(if choice {
                ParticleKind::Choice(parts)
            } else {
                ParticleKind::Sequence(parts)
            })
        } else {
            parts.pop()?
        };
        match mark {
            Some('?') => {
                whole.occurs = match whole.occurs {
                    Occurs::AtLeastOnce | Occurs::Any => Occurs::Any,
                    _ => Occurs::Optional,
                };
            }
            Some('*') => {
                whole.occurs = Occurs::Any;
                whole.require_choices(usize::MAX);
            }
            Some('+') => {
                // libxml2 looks only at the last two parts of the group it just read.
                let looked_at = if several { 2 } else { usize::MAX };
                let changed = whole.require_choices(looked_at);
                whole.occurs = if changed || whole.occurs.may_be_absent() {
                    Occurs::Any
                } else {
                    Occurs::AtLeastOnce
                };
            }
            _ => {}
        }
        Some(whole)
    }

    /// Drop `?` and `*` from the last `count` parts of a choice, and from the parts of a
    /// choice that ends it. True when there was one.
    fn require_choices(&mut self, count: usize) -> bool {
        let mut changed = false;
        let mut count = count;
        let mut group = self;
        while let ParticleKind::Choice(parts) = &mut group.kind {
            let first = parts.len().saturating_sub(count);
            for part in &mut parts[first..] {
                if part.occurs.may_be_absent() {
                    part.occurs = Occurs::Once;
                    changed = true;
                }
            }
            let Some(last) = parts.last_mut() else { break };
            count = usize::MAX;
            group = last;
        }
        changed
    }
}

/// The public and system id of a DTD, as written.
pub type SubsetIds = (Option<String>, Option<String>);

impl Document {
    /// The attributes whose value names an ID (`doc->refs`).
    pub fn referring_attributes(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.refs.values().flatten().copied()
    }

    /// The public and system id of the internal subset, and of the external one if it was read.
    pub fn subset_ids(&self) -> (&SubsetIds, Option<&SubsetIds>) {
        (&self.int_ids, self.ext_ids.as_ref())
    }

    /// The internal subset EXISTS (every DOCTYPE creates one, even
    /// without a `[...]` body) with its RAW `(ExternalID, SystemID)` literals —
    /// the same pair the parse road stores (parser.rs's `set_int_subset`
    /// counterpart, SAX2.c:351).
    pub fn set_int_subset(&mut self, public: Option<String>, system: Option<String>) {
        self.has_int_subset = true;
        self.int_ids = (public, system);
    }

    /// `doc->extSubset != NULL` plus its RAW ids (SAX2.c:404). The
    /// subset exists only when the DOCTYPE carried an identifier AND the loader
    /// could fetch the file.
    pub fn set_ext_subset(&mut self, public: Option<String>, system: Option<String>) {
        self.ext_ids = Some((public, system));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(name: &str, mark: char) -> Particle {
        Particle {
            kind: ParticleKind::Name(name.to_string()),
            occurs: Occurs::from_mark(Some(mark)),
        }
    }

    #[test]
    fn a_repeated_choice_needs_no_marks_inside() {
        let parts = vec![name("a", '?'), name("b", '*'), name("c", ' ')];
        let group = Particle::group(parts.clone(), true, Some('*')).unwrap();
        let plain = vec![name("a", ' '), name("b", ' '), name("c", ' ')];
        assert_eq!(group.kind, ParticleKind::Choice(plain));
        assert_eq!(group.occurs, Occurs::Any);
        // With '+' only the last two are looked at.
        let group = Particle::group(parts, true, Some('+')).unwrap();
        let some = vec![name("a", '?'), name("b", ' '), name("c", ' ')];
        assert_eq!(group.kind, ParticleKind::Choice(some));
        assert_eq!(group.occurs, Occurs::Any);
    }

    #[test]
    fn a_group_of_one_is_its_part() {
        let one = Particle::group(vec![name("c", '+')], false, Some('?')).unwrap();
        assert_eq!(one, name("c", '*'));
        let kept = Particle::group(vec![name("c", '?')], false, None).unwrap();
        assert_eq!(kept, name("c", '?'));
        assert!(Particle::group(Vec::new(), false, None).is_none());
    }

    #[test]
    fn the_parser_records_the_prolog() {
        let text = "<?xml version='1.0' encoding='utf-8' standalone='no'?><!--b--><!DOCTYPE d [\n\
            <!ELEMENT d (a?,(b|c)+)><!--in--><?p i?><!ATTLIST d k CDATA 'v'>\
            <!ENTITY e 'A&#66;'><!NOTATION n SYSTEM 's'>]><d/>";
        let doc = crate::parse::parser::parse(text.as_bytes()).unwrap();
        let prolog = doc.prolog.as_deref().unwrap();
        assert_eq!(prolog.encoding.as_deref(), Some("utf-8"));
        assert_eq!(prolog.standalone, 0);
        let doctype = prolog.doctype.as_ref().unwrap();
        assert_eq!(doctype.name.as_deref(), Some("d"));
        assert_eq!(doctype.before, 1);
        assert!(doctype.external.is_empty());
        let kinds: Vec<&str> = doctype
            .internal
            .iter()
            .map(|declaration| match declaration {
                Declaration::Element { .. } => "element",
                Declaration::Attribute { .. } => "attribute",
                Declaration::Entity { raw, .. } => raw.as_deref().unwrap_or("external"),
                Declaration::Notation { .. } => "notation",
                Declaration::Comment(text, line) => {
                    assert_eq!(*line, 2);
                    text
                }
                Declaration::Pi(target, ..) => target,
            })
            .collect();
        assert_eq!(
            kinds,
            ["element", "in", "p", "attribute", "A&#66;", "notation"]
        );
    }
}
