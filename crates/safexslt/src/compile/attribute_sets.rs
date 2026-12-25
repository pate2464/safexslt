//! Checks and messages for `xsl:attribute-set` at compile time (attributes.c).

/// The message `xsltParseStylesheetAttributeSet` writes when the `@name` is missing or EMPTY
/// (attributes.c:380-386). It is the group's ONE site that goes through `xsltGenericError`
/// DIRECTLY: NO context line in front of it (`context: false`) and NO `style->errors++`, so the
/// load SUCCEEDS (rc 0) and the element is never walked further — its children print NOTHING
/// (probed `b6.xsl`).
pub(super) const ATTRSET_NAME_MISSING: &str = "xsl:attribute-set : name is missing";

/// The four REJECTING messages of `xsltParseStylesheetAttributeSet` (attributes.c:390/404/509/521,
/// each `style->errors++` → the load fails at xslt.c:6715). They are ONE source, shared with the
/// runtime's [`crate::runtime::compile_attribute_set`], so a recorded line and the thrown `Error`
/// cannot drift. The two QName wordings carry the C's trailing period; the two namespace ones do
/// not.
pub(crate) fn attrset_bad_name(value: &str) -> String {
    format!("xsl:attribute-set : The name '{value}' is not a valid QName.")
}

pub(crate) fn attrset_unbound_prefix(prefix: &str, ncname: &str) -> String {
    format!("xsl:attribute-set : No namespace found for QName '{prefix}:{ncname}'")
}

pub(crate) fn attrset_use_bad_name(token: &str) -> String {
    format!("xsl:attribute-set : The name '{token}' in use-attribute-sets is not a valid QName.")
}

pub(crate) fn attrset_use_unbound_prefix(prefix: &str, ncname: &str) -> String {
    format!(
        "xsl:attribute-set : No namespace found for QName '{prefix}:{ncname}' \
         in use-attribute-sets"
    )
}
