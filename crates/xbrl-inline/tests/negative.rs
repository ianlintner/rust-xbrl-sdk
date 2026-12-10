//! Test-first negative fixtures for `xbrl-inline`.
//!
//! Every hostile or unsupported construct must produce a typed
//! `xbrl-inline:*` diagnostic and never an `Instance`. These cases were
//! authored before the extractor so that fail-closed behavior is the default,
//! not a later addition. See `fixtures/inline/README.md` for provenance.

use std::path::{Path, PathBuf};

use xbrl_inline::{ExtractOptions, extract_inline};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/inline")
        .join(name)
}

fn rule_of(name: &str, options: ExtractOptions) -> String {
    let path = fixture(name);
    let error = extract_inline(std::fs::File::open(&path).expect("open fixture"), options)
        .expect_err("hostile fixture must fail closed");
    assert_eq!(error.severity(), xbrl_core::diagnostic::Severity::Error);
    error.rule().as_str().to_owned()
}

#[test]
fn script_element_is_rejected_before_any_extraction() {
    assert_eq!(
        rule_of("script.xhtml", ExtractOptions::default()),
        "xbrl-inline:script-forbidden"
    );
}

#[test]
fn remote_reference_is_rejected_before_any_io() {
    assert_eq!(
        rule_of("remote.xhtml", ExtractOptions::default()),
        "xbrl-inline:remote-reference"
    );
}

#[test]
fn doctype_and_entity_declaration_are_rejected() {
    assert_eq!(
        rule_of("doctype.xhtml", ExtractOptions::default()),
        "xbrl-inline:doctype-forbidden"
    );
}

#[test]
fn nesting_beyond_the_shared_depth_limit_is_rejected() {
    assert_eq!(
        rule_of("deep.xhtml", ExtractOptions::default()),
        "xbrl-inline:limit-depth"
    );
}

#[test]
fn document_beyond_the_byte_budget_is_rejected() {
    let mut options = ExtractOptions::default();
    options.limits.max_document_bytes = 1024;
    assert_eq!(
        rule_of("oversize.xhtml", options),
        "xbrl-inline:limit-document-size"
    );
}

#[test]
fn a_missing_continuation_target_breaks_the_chain() {
    assert_eq!(
        rule_of("continuation-missing.xhtml", ExtractOptions::default()),
        "xbrl-inline:continuation-broken"
    );
}

#[test]
fn a_continuation_cycle_breaks_the_chain() {
    assert_eq!(
        rule_of("continuation-cycle.xhtml", ExtractOptions::default()),
        "xbrl-inline:continuation-cycle"
    );
}

#[test]
fn tuples_are_reported_as_unsupported() {
    assert_eq!(
        rule_of("tuple.xhtml", ExtractOptions::default()),
        "xbrl-inline:unsupported"
    );
}
