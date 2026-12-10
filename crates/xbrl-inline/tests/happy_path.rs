//! Happy-path extraction from the authored `basic.xhtml` fixture.

use std::path::{Path, PathBuf};

use xbrl_core::instance::Accuracy;
use xbrl_inline::{ExtractOptions, extract_inline};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/inline")
        .join(name)
}

#[test]
fn extracts_the_supported_inline_subset_into_an_instance() {
    let path = fixture("basic.xhtml");
    let instance = extract_inline(
        std::fs::File::open(&path).expect("open fixture"),
        ExtractOptions::default(),
    )
    .expect("the authored positive fixture must extract");

    assert_eq!(instance.schema_refs.len(), 1, "schema refs");
    assert_eq!(instance.contexts.len(), 2, "contexts");
    assert_eq!(instance.units.len(), 1, "units");
    assert_eq!(instance.facts.len(), 3, "facts");

    assert!(instance.schema_refs[0].href.ends_with("example.xsd"));
    assert_eq!(instance.contexts[0].id, "c1");
    assert_eq!(instance.contexts[1].id, "c2");
    assert_eq!(instance.units[0].id, "usd");

    let revenue = &instance.facts[0];
    assert_eq!(revenue.concept.local_name(), "Revenue");
    assert_eq!(revenue.context_ref, "c2");
    assert_eq!(revenue.unit_ref.as_deref(), Some("usd"));
    assert_eq!(revenue.value.as_deref(), Some("123000000"));
    // `format="ixt:numcommadot"` removes grouping commas and `scale="3"` means
    // the XBRL fact value is the displayed value × 10^3 (Inline XBRL 1.0 §2.1).
    assert_eq!(revenue.accuracy, Some(Accuracy::Decimals(-3)));

    let assets = &instance.facts[1];
    assert_eq!(assets.concept.local_name(), "Expenses");
    // `sign="-"` conveys negativity; parentheses are outside this slice.
    assert_eq!(assets.value.as_deref(), Some("-10"));
    assert_eq!(assets.accuracy, Some(Accuracy::Decimals(0)));

    let notes = &instance.facts[2];
    assert_eq!(notes.concept.local_name(), "Notes");
    assert_eq!(notes.context_ref, "c1");
    assert_eq!(notes.unit_ref, None);
    // Direct text, nested XHTML text and the continuation target are joined
    // with a single space, in document order.
    assert_eq!(
        notes.value.as_deref(),
        Some("Hello world and more"),
        "continuation text must be concatenated"
    );
}
