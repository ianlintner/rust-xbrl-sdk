//! Stable rule identifiers emitted by the DTS layer.
//!
//! Rule ids are part of the CLI/JSON contract: changing one is breaking.

/// A referenced local document does not exist or cannot be read.
pub const REFERENCE_NOT_FOUND: &str = "xbrl-taxonomy:reference-not-found";
/// A discovery path revisits a document already on its current stack.
pub const DISCOVERY_CYCLE: &str = "xbrl-taxonomy:discovery-cycle";
/// The DTS document budget was exceeded.
pub const LIMIT_DOCUMENTS: &str = "xbrl-taxonomy:limit-documents";
/// The number of discovered concepts, types or relationships was too large.
pub const LIMIT_ITEMS: &str = "xbrl-taxonomy:limit-items";
/// A class of document or XML construct this layer does not support.
pub const UNSUPPORTED: &str = "xbrl-taxonomy:unsupported";
/// The schema root is not `xs:schema` (or the linkbase root is not `link:linkbase`).
pub const INVALID_ROOT: &str = "xbrl-taxonomy:invalid-root";
/// Required or malformed schema/linkbase syntax.
pub const INVALID_STRUCTURE: &str = "xbrl-taxonomy:invalid-structure";
/// More than one XML ID definition in one document carries the same value.
pub const DUPLICATE_ID: &str = "xbrl-taxonomy:duplicate-id";
/// Two different elements expand to the same QName in one DTS.
pub const DUPLICATE_CONCEPT: &str = "xbrl-taxonomy:duplicate-concept";
/// Two different schema types expand to the same QName in one DTS.
pub const DUPLICATE_TYPE: &str = "xbrl-taxonomy:duplicate-type";
/// A locator's `xlink:href` names an id that no DTS document defines, names a
/// document outside the DTS, or names a non-concept component where a concept
/// is required.
pub const LOCATOR_UNRESOLVED: &str = "xbrl-taxonomy:locator-unresolved";
/// An arc endpoint label has no locator/resource in its extended link.
pub const ARC_UNRESOLVED: &str = "xbrl-taxonomy:arc-unresolved";
/// A presentation or calculation graph contains a cycle.
pub const GRAPH_CYCLE: &str = "xbrl-taxonomy:graph-cycle";
/// A QName-valued attribute uses an unbound prefix or cannot be represented.
pub const INVALID_QNAME: &str = "xbrl-taxonomy:invalid-qname";
/// An `order` or `weight` attribute is not a valid `xs:decimal`.
pub const INVALID_NUMERIC: &str = "xbrl-taxonomy:invalid-numeric";
/// An `xbrldt:typedDomainRef` does not resolve to an element declaration of the
/// schema that declared it (unresolved fragment, undiscovered document, or an
/// ID that is not an element).
pub const TYPED_DOMAIN_REF_UNRESOLVED: &str = "xbrl-taxonomy:typed-domain-ref-unresolved";
/// Two different default members are declared for one explicit dimension
/// anywhere in the DTS (Dimensions 1.0 §3.2.4).
pub const MULTIPLE_DIMENSION_DEFAULT: &str = "xbrl-taxonomy:multiple-dimension-default";
/// An `all`/`notAll` arc has no `xbrldt:contextElement`, or a value other than
/// `segment`/`scenario` (Dimensions 1.0 §3.1.2, §3.1.3; errata
/// `xbrldte:HasHypercubeMissingContextElementAttributeError`).
pub const HYPERCUBE_MISSING_CONTEXT_ELEMENT: &str =
    "xbrl-taxonomy:hypercube-missing-context-element";
/// The default member of an explicit dimension is not in that dimension's
/// domain tree (Dimensions 1.0 §2.2.1).
pub const DIMENSION_DEFAULT_NOT_MEMBER: &str = "xbrl-taxonomy:dimension-default-not-member";
/// A `dimension-default` arc names a typed dimension, or a typed dimension
/// carries a member tree; typed dimensions cannot have defaults or members.
pub const DIMENSION_DEFAULT_ON_TYPED: &str = "xbrl-taxonomy:dimension-default-on-typed";
/// A `domain-member` structure contains a cycle (Dimensions 1.0 §3.2.3).
pub const DIMENSION_CYCLE: &str = "xbrl-taxonomy:dimension-cycle";

/// Every rule id this crate can emit, for exhaustive checks and documentation.
pub const ALL: &[&str] = &[
    REFERENCE_NOT_FOUND,
    DISCOVERY_CYCLE,
    LIMIT_DOCUMENTS,
    LIMIT_ITEMS,
    UNSUPPORTED,
    INVALID_ROOT,
    INVALID_STRUCTURE,
    DUPLICATE_ID,
    DUPLICATE_CONCEPT,
    DUPLICATE_TYPE,
    LOCATOR_UNRESOLVED,
    ARC_UNRESOLVED,
    GRAPH_CYCLE,
    INVALID_QNAME,
    INVALID_NUMERIC,
    TYPED_DOMAIN_REF_UNRESOLVED,
    MULTIPLE_DIMENSION_DEFAULT,
    HYPERCUBE_MISSING_CONTEXT_ELEMENT,
    DIMENSION_DEFAULT_NOT_MEMBER,
    DIMENSION_DEFAULT_ON_TYPED,
    DIMENSION_CYCLE,
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use xbrl_core::diagnostic::RuleId;

    #[test]
    fn every_rule_is_valid_unique_and_prefixed() {
        let mut seen = HashSet::new();
        for id in ALL {
            assert!(RuleId::new(*id).is_ok(), "{id} is not a valid rule id");
            assert!(id.starts_with("xbrl-taxonomy:"), "{id} lacks prefix");
            assert!(seen.insert(*id), "{id} is duplicated");
        }
    }
}
