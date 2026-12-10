//! Regression tests for review findings on the first inline slice.

use std::path::{Path, PathBuf};

use xbrl_core::instance::Accuracy;
use xbrl_inline::{ExtractOptions, extract_inline};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/inline")
        .join(name)
}

fn extract(name: &str) -> Result<xbrl_core::instance::Instance, xbrl_core::diagnostic::Diagnostic> {
    extract_inline(
        std::fs::File::open(fixture(name)).expect("open fixture"),
        ExtractOptions::default(),
    )
}

fn rule(name: &str) -> String {
    extract(name)
        .expect_err("fixture must fail closed")
        .rule()
        .as_str()
        .to_owned()
}

#[test]
fn scale_multiplies_the_displayed_value() {
    // Inline XBRL 1.0 §2.1: the fact value is the displayed value times
    // 10^scale. 123,000 with scale=3 is 123000000, not 123.
    let instance = extract("basic.xhtml").expect("basic fixture extracts");
    assert_eq!(instance.facts[0].value.as_deref(), Some("123000000"));
    assert_eq!(instance.facts[0].accuracy, Some(Accuracy::Decimals(-3)));
}

#[test]
fn a_negative_scale_shifts_the_decimal_point_left() {
    let source = concat!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml" "#,
        r#"xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:ex="http://example.com/taxonomy" "#,
        r#"xmlns:link="http://www.xbrl.org/2003/linkbase" xmlns:xlink="http://www.w3.org/1999/xlink">"#,
        "<body><ix:hidden><ix:references><link:schemaRef id=\"s\" xlink:type=\"simple\" xlink:href=\"example.xsd\"/></ix:references></ix:hidden>",
        "<p><ix:nonFraction name=\"ex:Rate\" contextRef=\"c\" ",
        "decimals=\"2\" scale=\"-2\">12</ix:nonFraction></p></body></html>",
    );
    let instance = extract_inline(source.as_bytes(), ExtractOptions::default())
        .expect("negative scale extracts");
    assert_eq!(instance.facts[0].value.as_deref(), Some("0.12"));
}

#[test]
fn out_of_range_scales_fail_closed_quickly() {
    assert_eq!(rule("scale-out-of-range.xhtml"), "xbrl-inline:unsupported");
    let source = concat!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml" "#,
        r#"xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:ex="http://example.com/taxonomy">"#,
        "<body><p><ix:nonFraction name=\"ex:X\" contextRef=\"c\" scale=\"-2147483648\">1",
        "</ix:nonFraction></p></body></html>",
    );
    let error = extract_inline(source.as_bytes(), ExtractOptions::default())
        .expect_err("minimum i32 scale must not panic");
    assert_eq!(error.rule().as_str(), "xbrl-inline:unsupported");
}

#[test]
fn entity_encoded_names_cannot_inject_instance_markup() {
    assert_eq!(rule("injected-name.xhtml"), "xbrl-inline:unsupported");
}

#[test]
fn non_numeric_displayed_text_is_rejected() {
    assert_eq!(rule("non-numeric.xhtml"), "xbrl-inline:unsupported");
    let source = concat!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml" "#,
        r#"xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:ex="http://example.com/taxonomy">"#,
        "<body><p><ix:nonFraction name=\"ex:X\" contextRef=\"c\" sign=\"-\">-5",
        "</ix:nonFraction></p></body></html>",
    );
    assert_eq!(
        extract_inline(source.as_bytes(), ExtractOptions::default())
            .expect_err("double sign must be rejected")
            .rule()
            .as_str(),
        "xbrl-inline:unsupported"
    );
}

#[test]
fn namespaces_declared_on_inner_elements_are_resolved() {
    let instance = extract("inner-namespaces.xhtml").expect("inner prefixes resolve");
    assert_eq!(instance.schema_refs.len(), 1);
    assert_eq!(instance.contexts.len(), 1);
    assert_eq!(instance.units.len(), 1);
    assert_eq!(instance.facts.len(), 1);
    assert_eq!(instance.facts[0].value.as_deref(), Some("1234"));
}

#[test]
fn every_non_file_uri_scheme_is_a_remote_reference() {
    for href in [
        "http:host/x",
        "https:host/x",
        "data:text/plain,x",
        "javascript:alert(1)",
    ] {
        let source = format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:ix="http://www.xbrl.org/2013/inlineXBRL">"#,
        );
        let source = format!("{source}<body><p><a href=\"{href}\">x</a></p></body></html>");
        assert_eq!(
            extract_inline(source.as_bytes(), ExtractOptions::default())
                .expect_err("remote scheme must fail closed")
                .rule()
                .as_str(),
            "xbrl-inline:remote-reference",
            "{href}"
        );
    }
}
