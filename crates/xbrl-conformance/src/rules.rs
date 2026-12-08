//! Stable rule identifiers for suite-level findings.
//!
//! Consumers filter diagnostics on these strings, so changing one is a breaking
//! change (see `docs/architecture.md`). Every constant is a valid
//! [`xbrl_core::diagnostic::RuleId`]; a unit test enforces that.

/// The suite root directory cannot be opened or is not a directory.
pub const SUITE_ROOT_NOT_ACCESSIBLE: &str = "xbrl-conformance:suite-root-not-accessible";
/// The suite index (or a testcase file it names) is not well-formed XML.
pub const MALFORMED: &str = "xbrl-conformance:malformed";
/// The suite index or testcase uses elements or attributes outside the
/// supported subset (fail closed).
pub const UNSUPPORTED_STRUCTURE: &str = "xbrl-conformance:unsupported-structure";
/// A reference points outside the suite directory.
pub const PATH_ESCAPE: &str = "xbrl-conformance:path-escape";
/// A reference uses a non-`file` scheme (network or otherwise remote).
pub const REMOTE_URI: &str = "xbrl-conformance:remote-uri";
/// A referenced file does not exist inside the suite directory.
pub const NOT_FOUND: &str = "xbrl-conformance:not-found";
/// A suite or file budget was exhausted.
pub const LIMIT_EXCEEDED: &str = "xbrl-conformance:limit-exceeded";
/// The suite index or testcase violates its required shape (missing attribute,
/// wrong root element, empty reference, ...).
pub const INVALID_STRUCTURE: &str = "xbrl-conformance:invalid-structure";
/// An XBRL error code has no `xbrl-validate:*` equivalent; the case cannot be
/// decided and is reported as unsupported, never as passing.
pub const UNSUPPORTED_ERROR_CODE: &str = "xbrl-conformance:unsupported-error-code";
/// The variation cannot be decided because the runner or the SDK had no
/// complete input: a DTS that the SDK could not load, more than one `<data>`
/// run, or an input whose load produced an `xbrl-validate:unsupported` or
/// `xbrl-validate:limit-exceeded` finding. Reported as unsupported, never as
/// passing and never as errored.
pub const UNDECIDED: &str = "xbrl-conformance:undecided";
/// A `<result>` that declares neither an `<error>` code nor a `<table>` but is
/// not an empty element either (for example `<result><error/></result>` or
/// `<result><table/></table></result>`) is a broken expectation, not a claim
/// that the instance is error-free. Reported as errored.
pub const EMPTY_EXPECTATION: &str = "xbrl-conformance:empty-expectation";

/// Every rule id this crate can emit, for exhaustive checks and documentation.
pub const ALL: &[&str] = &[
    SUITE_ROOT_NOT_ACCESSIBLE,
    MALFORMED,
    UNSUPPORTED_STRUCTURE,
    PATH_ESCAPE,
    REMOTE_URI,
    NOT_FOUND,
    LIMIT_EXCEEDED,
    INVALID_STRUCTURE,
    UNSUPPORTED_ERROR_CODE,
    UNDECIDED,
    EMPTY_EXPECTATION,
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use xbrl_core::diagnostic::RuleId;

    #[test]
    fn every_rule_constant_is_a_valid_unique_rule_id() {
        let mut seen = HashSet::new();
        for id in ALL {
            assert!(RuleId::new(*id).is_ok(), "{id} is not a valid RuleId");
            assert!(id.starts_with("xbrl-conformance:"), "{id} lacks the prefix");
            assert!(seen.insert(*id), "{id} is duplicated");
        }
    }
}
