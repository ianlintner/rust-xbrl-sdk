//! Fixture smoke: local files only (`fixtures/instance/basic.xml` and
//! `fixtures/taxonomy/*`) are loaded into the typed model, rendered, and compared
//! with the checked-in goldens in `fixtures/render/`.
//!
//! Regenerate goldens (then review the diff by hand) with
//! `XBRL_RENDER_BLESS=1 cargo test -p xbrl-render --test smoke`.

use std::fs::File;
use std::path::{Path, PathBuf};

use xbrl_render::{
    RenderInput, RenderOptions, build_reports, render_csv, render_html, render_text,
};
use xbrl_taxonomy::dts::DtsBuilder;
use xbrl_xml::instance::parse_instance;
use xbrl_xml::limits::Limits;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn check(name: &str, actual: &str) {
    let path = fixtures().join("render").join(name);
    if std::env::var_os("XBRL_RENDER_BLESS").is_some() {
        std::fs::write(&path, actual).unwrap();
    }
    let expected = std::fs::read_to_string(&path).unwrap();
    assert_eq!(expected, actual, "golden mismatch: {name}");
}

#[test]
fn example_taxonomy_and_instance_match_goldens() {
    let instance = parse_instance(
        File::open(fixtures().join("instance/basic.xml")).unwrap(),
        Limits::default(),
    )
    .unwrap();
    let dts = DtsBuilder::new(fixtures().join("taxonomy"))
        .unwrap()
        .discover("example.xsd")
        .unwrap();
    let reports = build_reports(
        &RenderInput {
            instance: &instance,
            relationships: dts.relationships(),
            labels: dts.all_labels(),
            concepts: dts.concepts(),
            dimensions: Some(dts.dimensions()),
        },
        &RenderOptions::default(),
    );
    assert!(!reports.is_empty());
    check("example.txt", &render_text(&reports));
    check("example.html", &render_html(&reports));
    check("example.csv", &render_csv(&reports[0]));
}

fn dimensional_case(instance_name: &str, golden: &str) {
    let instance = parse_instance(
        File::open(fixtures().join("instance").join(instance_name)).unwrap(),
        Limits::default(),
    )
    .unwrap();
    let dts = DtsBuilder::new(fixtures().join("taxonomy"))
        .unwrap()
        .discover("example-dimensions-render.xsd")
        .unwrap();
    let reports = build_reports(
        &RenderInput {
            instance: &instance,
            relationships: dts.relationships(),
            labels: dts.all_labels(),
            concepts: dts.concepts(),
            dimensions: Some(dts.dimensions()),
        },
        &RenderOptions::default(),
    );
    let text = render_text(&reports);
    let html = render_html(&reports);
    let csv = render_csv(&reports[0]);
    assert!(
        !text.contains("[unsupported: dimensional context]"),
        "{golden}: {text}"
    );
    check(golden, &text);
    check(&golden.replace(".txt", ".html"), &html);
    check(&golden.replace(".txt", ".csv"), &csv);
}

#[test]
fn explicit_dimension_goldens() {
    dimensional_case(
        "dimensional-render-explicit.xml",
        "dimensional-explicit.txt",
    );
}

#[test]
fn typed_dimension_goldens() {
    dimensional_case("dimensional-render-typed.xml", "dimensional-typed.txt");
}

/// A context whose aspects cannot be resolved is never silently rendered as a
/// plain column: a stated default, an unusable member, a wrong typed domain,
/// an undeclared dimension, a mismatched context element and non-member
/// extension content all keep the explicit unsupported cell state.
#[test]
fn unresolvable_aspects_keep_unsupported_state() {
    for name in [
        "dimensional-invalid-default.xml",
        "dimensional-invalid-member.xml",
        "dimensional-invalid-typed.xml",
        "dimensional-invalid-undeclared.xml",
        "dimensional-render-foreign-scenario.xml",
    ] {
        let text = render_dimensional(name, true);
        assert!(
            text.contains("[unsupported: dimensional context]"),
            "{name} must fail closed: {text}"
        );
    }
}

#[test]
fn mismatched_context_element_keeps_unsupported_state() {
    let instance = parse_instance(
        File::open(fixtures().join("instance/dimensional-render-mismatched-context.xml")).unwrap(),
        Limits::default(),
    )
    .unwrap();
    let dts = DtsBuilder::new(fixtures().join("taxonomy/render-mismatch"))
        .unwrap()
        .discover("mismatch.xsd")
        .unwrap();
    let reports = build_reports(
        &RenderInput {
            instance: &instance,
            relationships: dts.relationships(),
            labels: dts.all_labels(),
            concepts: dts.concepts(),
            dimensions: Some(dts.dimensions()),
        },
        &RenderOptions::default(),
    );
    let text = render_text(&reports);
    assert!(
        text.contains("[unsupported: dimensional context]"),
        "mismatched context element must fail closed: {text}"
    );
}

#[test]
fn no_dts_keeps_unsupported_state() {
    let text = render_dimensional("dimensional-render-explicit.xml", false);
    assert!(
        text.contains("[unsupported: dimensional context]"),
        "no DTS must fail closed: {text}"
    );
}

fn render_dimensional(instance_name: &str, with_dims: bool) -> String {
    let instance = parse_instance(
        File::open(fixtures().join("instance").join(instance_name)).unwrap(),
        Limits::default(),
    )
    .unwrap();
    let dts = DtsBuilder::new(fixtures().join("taxonomy"))
        .unwrap()
        .discover("example-dimensions-render.xsd")
        .unwrap();
    let reports = build_reports(
        &RenderInput {
            instance: &instance,
            relationships: dts.relationships(),
            labels: dts.all_labels(),
            concepts: dts.concepts(),
            dimensions: with_dims.then(|| dts.dimensions()),
        },
        &RenderOptions::default(),
    );
    render_text(&reports)
}
