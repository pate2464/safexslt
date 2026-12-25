//! The compiled template bodies stay with their stylesheet: compiling those of DocBook takes longer than most of its runs.
//! libxslt keeps them in the nodes (`node->psvi`), from `xsltParseTemplateContent` on.

use super::*;
use std::sync::OnceLock;

/// The compiled bodies of a stylesheet, which stay with it so that later runs don't compile them again.
#[derive(Default)]
pub(crate) struct CompiledBodies(OnceLock<InstructionSets>);

impl Clone for CompiledBodies {
    /// Empty: a copy of a stylesheet may be changed before it is used.
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for CompiledBodies {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.get().is_some() {
            "compiled"
        } else {
            "not compiled"
        })
    }
}

/// The compiled bodies of `style`: those of an earlier run, or new ones, whose warnings are printed.
pub(super) fn compiled_bodies(style: &Stylesheet) -> Result<&InstructionSets, Error> {
    if let Some(sets) = style.bodies.0.get() {
        return Ok(sets);
    }
    let sets = compile_instructions(style)?;
    Ok(style.bodies.0.get_or_init(|| sets))
}

/// What compiling the bodies of a stylesheet found.
pub struct BodyCheck {
    /// The lines to report, in the order libxslt writes them.
    pub lines: Vec<String>,
    /// The warnings of the principal stylesheet, what C adds to `style->warnings`. Those
    /// of an import belong to the imported stylesheet (imports.c:171).
    pub warnings: usize,
    /// Whether the stylesheet has errors, so that C returns none (xslt.c:6715).
    pub failed: bool,
}

/// Compile the bodies of a stylesheet for their errors and warnings.
///
/// libxslt compiles them while it parses the stylesheet; the engine does it when a run
/// starts. A caller that hands out the stylesheet in between has to ask here, report the
/// lines, and set [`Stylesheet::bodies_checked`] so that a run doesn't print them again.
///
/// There is nothing to report when they were compiled together with the stylesheet.
pub fn check_bodies(style: &Stylesheet) -> BodyCheck {
    if style.bodies_checked {
        return BodyCheck {
            lines: Vec::new(),
            warnings: 0,
            failed: false,
        };
    }
    match collect_walk(style) {
        Ok((sets, pending)) => {
            let failed = pending.lines.iter().any(|l| l.fatal);
            if !failed {
                style.bodies.0.get_or_init(|| sets);
            }
            BodyCheck {
                failed,
                warnings: pending.warnings,
                lines: pending.lines.into_iter().map(|l| l.text).collect(),
            }
        }
        Err(e) => BodyCheck {
            lines: Some(e.verbatim().to_string())
                .filter(|text| !text.is_empty())
                .into_iter()
                .collect(),
            warnings: 0,
            failed: true,
        },
    }
}

/// Messages with the element that each is about, `None` for what is found after all elements.
type PlacedMessages = Vec<(Option<NodeId>, CompileDiag)>;

/// Compile the bodies of a stylesheet that has other messages. The second value tells whether there are errors.
pub(crate) fn body_messages(style: &Stylesheet) -> Result<(PlacedMessages, bool), Error> {
    let (sets, pending) = collect_walk(style)?;
    let failed = pending.lines.iter().any(|line| line.fatal);
    if !failed {
        style.bodies.0.get_or_init(|| sets);
    }
    let lines = pending
        .lines
        .into_iter()
        .filter(|line| !line.text.is_empty());
    let messages = lines.map(|line| {
        let mut diag = crate::compile::bare_diag(line.text, Vec::new());
        if line.counted {
            diag.severity = DiagSeverity::Warning;
        }
        (line.node, diag)
    });
    Ok((messages.collect(), failed))
}

/// Compile the bodies for their errors only, when there is nothing to transform.
///
/// libxslt finds all errors while it parses (xslt.c:6715), so `xsltproc style.xsl` without an input fails for them
/// too. Warnings go to the error stream, as in a run.
pub fn validate_engine(style: &Stylesheet) -> Result<(), Error> {
    compiled_bodies(style)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(body: &str) -> Stylesheet {
        let text = format!(
            r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:template match="/">{body}</xsl:template></xsl:stylesheet>"#
        );
        Stylesheet::compile(crate::parse::parse(text.as_bytes()).unwrap()).unwrap()
    }

    /// Programs run transforms with one stylesheet in several threads at once.
    #[test]
    fn a_stylesheet_can_be_shared_between_threads() {
        fn shareable<T: Send + Sync>(_: &T) {}
        let style = sheet(r#"<r><xsl:value-of select="1"/></r>"#);
        shareable(&style);
        std::thread::scope(|scope| {
            let runs: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| std::ptr::from_ref(compiled_bodies(&style).unwrap()) as usize)
                })
                .collect();
            let tables: std::collections::HashSet<usize> =
                runs.into_iter().map(|r| r.join().unwrap()).collect();
            assert_eq!(tables.len(), 1);
        });
    }

    #[test]
    fn the_bodies_are_compiled_once() {
        let style = sheet(r#"<r><xsl:value-of select="1"/></r>"#);
        assert_eq!(format!("{:?}", style.bodies), "not compiled");
        let first: *const InstructionSets = compiled_bodies(&style).unwrap();
        assert!(std::ptr::eq(first, compiled_bodies(&style).unwrap()));
        assert_eq!(format!("{:?}", style.bodies), "compiled");
        // A copy starts anew.
        assert_eq!(format!("{:?}", style.clone().bodies), "not compiled");
    }

    #[test]
    fn a_check_keeps_the_bodies_unless_they_are_wrong() {
        let good = sheet(r#"<xsl:if test="1"/>"#);
        assert!(!check_bodies(&good).failed);
        assert_eq!(format!("{:?}", good.bodies), "compiled");
        let bad = sheet(r#"<xsl:value-of select="1+"/>"#);
        assert!(check_bodies(&bad).failed);
        assert_eq!(format!("{:?}", bad.bodies), "not compiled");
        assert!(compiled_bodies(&bad).is_err());
    }
}
