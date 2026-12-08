//! XBRL error code to SDK rule id mapping.
//!
//! A conformance testcase lists the error codes it expects, for example
//! `xbrl:contextPeriodType`, `xbrl:schemaRefElementMissing` or
//! `xbrldie:PrimaryItemDimensionallyInvalidError`. The SDK reports
//! `xbrl-validate:*` rule ids instead, so a case can only be decided when every
//! expected code has an equivalent rule id. [`rule_id_for`] returns that
//! equivalent, or `None` — and `None` makes the variation
//! [`crate::Status::Unsupported`]; it never counts as passing.
//!
//! The table is deliberately small: it lists only codes whose check
//! `xbrl-validate` actually performs. Codes for Dimensions, Inline, Formula or
//! any other family the SDK does not implement have no entry, so a suite case
//! that depends on them is reported as unsupported rather than misjudged.

use xbrl_validate::rules as validate;

/// One mapping row: an XBRL error code and the SDK rule id that covers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeMapping {
    /// The error code as it appears in the suite `<error>` element.
    pub code: &'static str,
    /// The `xbrl-validate:*` rule id reported for that condition.
    pub rule: &'static str,
    /// What the mapping covers, for the report.
    pub scope: &'static str,
}

/// Every code this crate can decide.
pub const MAPPINGS: &[CodeMapping] = &[
    CodeMapping {
        code: "xbrl:duplicateFact",
        rule: validate::DUPLICATE_INCONSISTENT,
        scope: "identical aspects with disagreeing values",
    },
    CodeMapping {
        code: "xbrl:idUnresolved",
        rule: validate::UNRESOLVED_REFERENCE,
        scope: "contextRef/unitRef with no definition",
    },
    CodeMapping {
        code: "xbrl:calculationInconsistent",
        rule: validate::CALCULATION_INCONSISTENT,
        scope: "summation-item reconciliation at reported accuracy",
    },
    CodeMapping {
        code: "xbrl:itemValueNotInfinite",
        rule: validate::NON_NUMERIC_VALUE,
        scope: "numeric fact value that is not an exact XSD decimal",
    },
    CodeMapping {
        code: "xbrl:schemaRefElementMissing",
        rule: validate::STRUCTURAL,
        scope: "instance with no schemaRef",
    },
];

/// Returns the SDK rule id that covers `code`, or `None` when the SDK has no
/// equivalent for it.
#[must_use]
pub fn rule_id_for(code: &str) -> Option<&'static str> {
    let code = code.trim();
    MAPPINGS
        .iter()
        .find(|mapping| mapping.code == code)
        .map(|mapping| mapping.rule)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mapping_points_at_a_validate_rule() {
        for mapping in MAPPINGS {
            assert!(
                validate::ALL.contains(&mapping.rule),
                "{} maps to non-validate rule {}",
                mapping.code,
                mapping.rule
            );
            assert!(mapping.code.starts_with("xbrl:"), "{}", mapping.code);
        }
    }

    #[test]
    fn unknown_families_have_no_equivalent() {
        assert_eq!(
            rule_id_for(" xbrl:duplicateFact "),
            Some(validate::DUPLICATE_INCONSISTENT)
        );
        assert_eq!(
            rule_id_for("xbrldie:PrimaryItemDimensionallyInvalidError"),
            None
        );
        assert_eq!(rule_id_for(""), None);
    }
}
