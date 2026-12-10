//! Regression tests for the namespace-scope and numeric-format review findings.

use xbrl_core::instance::Instance;
use xbrl_inline::{ExtractOptions, extract_inline};

fn extract(source: &str) -> Result<Instance, xbrl_core::diagnostic::Diagnostic> {
    extract_inline(source.as_bytes(), ExtractOptions::default())
}

fn head(extra: &str) -> String {
    format!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:ex="http://example.com/taxonomy" xmlns:ixt="http://www.xbrl.org/inlineXBRL/transformation/2010-04-20" xmlns:link="http://www.xbrl.org/2003/linkbase" xmlns:xlink="http://www.w3.org/1999/xlink" {extra}><body><ix:hidden><ix:references><link:schemaRef id="s" xlink:type="simple" xlink:href="example.xsd"/></ix:references></ix:hidden>"#
    )
}

fn fact(parts: &[&str]) -> String {
    format!("{}</body></html>", parts.concat())
}

#[test]
fn sibling_prefix_rebinding_cannot_change_an_earlier_fact() {
    let source = head("")
        + &fact(&[
            r#"<p xmlns:ex="http://example.com/A"><ix:nonFraction name="ex:X" contextRef="c" decimals="0">7</ix:nonFraction></p>"#,
            r#"<p xmlns:ex="http://example.com/B"><ix:nonFraction name="ex:Y" contextRef="c" decimals="0">8</ix:nonFraction></p>"#,
        ]);
    let instance = extract(&source).expect("sibling scopes are independent");
    assert_eq!(instance.facts.len(), 2);
    assert_eq!(
        instance.facts[0].concept.namespace(),
        "http://example.com/A"
    );
    assert_eq!(
        instance.facts[1].concept.namespace(),
        "http://example.com/B"
    );
}

#[test]
fn a_leading_dot_decimal_is_preserved() {
    let source = head("")
        + &fact(&[
            r#"<p><ix:nonFraction name="ex:Rate" contextRef="c" decimals="2">.5</ix:nonFraction></p>"#,
        ]);
    let instance = extract(&source).expect("xs:decimal .5 is in the supported subset");
    assert_eq!(instance.facts[0].value.as_deref(), Some(".5"));
}

#[test]
fn numcomma_is_a_decimal_separator_and_numcommadot_is_grouping() {
    let source = head("")
        + &fact(&[
            r#"<p><ix:nonFraction name="ex:A" contextRef="c" decimals="1" format="ixt:numcomma">12,5</ix:nonFraction>"#,
            r#"<ix:nonFraction name="ex:B" contextRef="c" decimals="1" format="ixt:numcommadot">1,234.5</ix:nonFraction></p>"#,
        ]);
    let instance = extract(&source).expect("registry formats resolve through the ixt prefix");
    assert_eq!(instance.facts.len(), 2);
    assert_eq!(instance.facts[0].value.as_deref(), Some("12.5"));
    assert_eq!(instance.facts[1].value.as_deref(), Some("1234.5"));
}

#[test]
fn format_prefix_must_be_bound_to_the_transformation_registry() {
    let source = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:ex="http://example.com/taxonomy" xmlns:wrong="http://example.com/not-ixt" xmlns:link="http://www.xbrl.org/2003/linkbase" xmlns:xlink="http://www.w3.org/1999/xlink"><body><ix:hidden><ix:references><link:schemaRef id="s" xlink:type="simple" xlink:href="example.xsd"/></ix:references></ix:hidden>"#
        .to_owned()
        + &fact(&[r#"<p><ix:nonFraction name="ex:A" contextRef="c" decimals="1" format="wrong:numcomma">12,5</ix:nonFraction></p>"#]);
    assert_eq!(
        extract(&source)
            .expect_err("a foreign format registry must fail closed")
            .rule()
            .as_str(),
        "xbrl-inline:unsupported"
    );
}

#[test]
fn inner_default_namespace_does_not_leak_into_synthesized_instance() {
    let source = head("")
        + &fact(&[
            r#"<svg xmlns="http://www.w3.org/2000/svg"><ix:nonFraction name="ex:X" contextRef="c" decimals="0">4</ix:nonFraction></svg>"#,
        ]);
    let instance = extract(&source).expect("an inner default namespace is scoped to its subtree");
    assert_eq!(instance.facts.len(), 1);
    assert_eq!(instance.facts[0].value.as_deref(), Some("4"));
}
