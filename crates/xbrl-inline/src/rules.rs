//! Stable rule identifiers for findings the inline layer produces.
//!
//! All ids use the `xbrl-inline:` prefix. Rule ids are consumer-visible and a
//! rename is a breaking change (see `docs/architecture.md`).

/// A `<script>` element was present; no script is ever executed.
pub const SCRIPT_FORBIDDEN: &str = "xbrl-inline:script-forbidden";
/// A remote `href`/`src`/`schemaLocation` was present; nothing is fetched.
pub const REMOTE_REFERENCE: &str = "xbrl-inline:remote-reference";
/// A DOCTYPE declaration was present; entity expansion is refused.
pub const DOCTYPE_FORBIDDEN: &str = "xbrl-inline:doctype-forbidden";
/// The document exceeded the byte budget.
pub const LIMIT_DOCUMENT_SIZE: &str = "xbrl-inline:limit-document-size";
/// Element nesting exceeded the shared depth limit.
pub const LIMIT_DEPTH: &str = "xbrl-inline:limit-depth";
/// Too many inline elements were materialized.
pub const LIMIT_ELEMENTS: &str = "xbrl-inline:limit-elements";
/// The root element is not `xhtml:html`.
pub const INVALID_ROOT: &str = "xbrl-inline:invalid-root";
/// A continuation target was missing or had no usable id.
pub const CONTINUATION_BROKEN: &str = "xbrl-inline:continuation-broken";
/// A continuation chain contained a cycle.
pub const CONTINUATION_CYCLE: &str = "xbrl-inline:continuation-cycle";
/// A construct is a documented non-goal or an unsupported inline subset.
pub const UNSUPPORTED: &str = "xbrl-inline:unsupported";
/// The document could not be read.
pub const IO_ERROR: &str = "xbrl-inline:io-error";

/// Every rule id this crate can emit.
pub const ALL: &[&str] = &[
    SCRIPT_FORBIDDEN,
    REMOTE_REFERENCE,
    DOCTYPE_FORBIDDEN,
    LIMIT_DOCUMENT_SIZE,
    LIMIT_DEPTH,
    LIMIT_ELEMENTS,
    INVALID_ROOT,
    CONTINUATION_BROKEN,
    CONTINUATION_CYCLE,
    UNSUPPORTED,
    IO_ERROR,
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use xbrl_core::diagnostic::RuleId;

    #[test]
    fn every_rule_id_is_valid_and_prefixed() {
        let mut seen = HashSet::new();
        for id in ALL {
            assert!(RuleId::new(*id).is_ok(), "{id}");
            assert!(id.starts_with("xbrl-inline:"), "{id}");
            assert!(seen.insert(*id), "duplicate {id}");
        }
    }
}
