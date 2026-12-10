//! Behavioral fixtures for the XBRL Dimensions 1.0 rule family.
//!
//! Provenance: every instance below is authored in this file or in
//! `fixtures/instance/dimensional-*.xml` from XBRL Dimensions 1.0
//! Recommendation 2012-01-25 with errata through 2012-01-25, §2.1–2.4,
//! against the authored taxonomy `fixtures/taxonomy/example-dimensions.xsd`.
//! No third-party corpus is vendored and no conformance pass is claimed.
//! Official suite (not vendored, not run):
//! https://www.xbrl.org/2025/XBRL-XDT-CONF-2025-09-09.zip

use std::path::{Path, PathBuf};

use xbrl_core::diagnostic::Severity;
use xbrl_core::instance::{Accuracy, Instance};
use xbrl_taxonomy::dts::{Dts, DtsBuilder};
use xbrl_validate::{RuleSet, ValidationReport, Validator};
use xbrl_xml::instance::parse_instance;
use xbrl_xml::limits::Limits;

const RULES: [&str; 5] = [
    "xbrl-validate:dimension-undeclared",
    "xbrl-validate:dimension-member-invalid",
    "xbrl-validate:dimension-typed-member-invalid",
    "xbrl-validate:dimension-default-stated",
    "xbrl-validate:dimension-hypercube-invalid",
];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .canonicalize()
        .expect("fixtures directory")
}

fn dimensions_dts() -> Dts {
    DtsBuilder::new(fixtures().join("taxonomy"))
        .expect("builder")
        .discover("example-dimensions.xsd")
        .expect("authored DTS must load")
}

fn load(relative: &str) -> Instance {
    let path = fixtures().join(relative);
    let bytes = std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    parse_instance(bytes.as_slice(), Limits::default()).expect("fixture must parse")
}

fn report(instance: &Instance, dts: &Dts) -> ValidationReport {
    Validator::default().validate(instance, Some(dts))
}

fn dimensions_only() -> Validator {
    Validator::new(
        RuleSet {
            structural: false,
            references: false,
            duplicate_consistency: false,
            calculation: false,
            dimensions: true,
        },
        Default::default(),
    )
}

fn ids(report: &ValidationReport) -> Vec<String> {
    report
        .findings()
        .iter()
        .map(|finding| finding.rule().as_str().to_owned())
        .collect()
}

/// A context-level member defect is reported on the context, and the fact that
/// uses that context is separately reported as dimensionally invalid: both
/// must carry `expected` first, and no other rule may appear.
fn assert_only(instance: &Instance, dts: &Dts, expected: &str) {
    let report = report(instance, dts);
    assert_eq!(ids(&report)[0], expected, "{:?}", report.findings());
    assert!(
        ids(&report)
            .iter()
            .all(|id| id == expected || id == "xbrl-validate:dimension-hypercube-invalid"),
        "{:?}",
        report.findings()
    );
    assert_eq!(report.findings()[0].severity(), Severity::Error);
    assert!(report.findings()[0].span().is_some());
}

// --- Positive cases ------------------------------------------------------

#[test]
fn dimensional_valid_fixture_is_clean() {
    let dts = dimensions_dts();
    let instance = load("instance/dimensional-valid.xml");
    assert_eq!(instance.contexts[0].dimensions.len(), 2);
    assert!(instance.contexts[2].dimensions.is_empty());
    let report = report(&instance, &dts);
    assert!(report.is_clean(), "{:?}", report.findings());
    assert!(report.executed().contains(&"dimensions"));
}

#[test]
fn unstated_default_member_is_a_valid_combination() {
    // §2.2.1: an unstated dimension takes the default member, so a context
    // that omits a dimension with a default (ProductDimension here) is legal.
    let dts = dimensions_dts();
    let instance = load("instance/dimensional-valid.xml");
    let report = dimensions_only().validate(&instance, Some(&dts));
    assert!(
        report.findings().is_empty(),
        "no default member is stated: {:?}",
        report.findings()
    );
}

#[test]
fn non_dimensional_extension_content_stays_outside_the_member_rules() {
    // An extension element that is not xbrldi content is not a dimension, but
    // it is also not interpreted; the report must not pretend it was checked.
    let dts = dimensions_dts();
    let xml = include_str!("../../../fixtures/instance/basic.xml");
    let instance = parse_instance(xml.as_bytes(), Limits::default()).expect("basic.xml");
    let report = dimensions_only().validate(&instance, Some(&dts));
    assert!(report.findings().is_empty(), "{:?}", report.findings());
}

// --- Negative cases, one per rule id -------------------------------------

#[test]
fn undeclared_dimension_is_reported() {
    let dts = dimensions_dts();
    let instance = load("instance/dimensional-invalid-undeclared.xml");
    assert_only(&instance, &dts, "xbrl-validate:dimension-undeclared");
}

#[test]
fn unusable_domain_member_is_reported() {
    // §2.1.1 / §2.1.4: Widgets sits in ProductDimension's domain tree but its
    // domain-member arc is usable="false".
    let dts = dimensions_dts();
    let instance = load("instance/dimensional-invalid-member.xml");
    assert_only(&instance, &dts, "xbrl-validate:dimension-member-invalid");
}

#[test]
fn typed_member_of_the_wrong_element_is_reported() {
    // §2.1.2: the member element must be xbrldt:typedDomainRef (PeriodDomain).
    let dts = dimensions_dts();
    let instance = load("instance/dimensional-invalid-typed.xml");
    assert_only(
        &instance,
        &dts,
        "xbrl-validate:dimension-typed-member-invalid",
    );
}

#[test]
fn stating_the_default_member_is_reported() {
    // §2.2.1: AllProducts is ProductDimension's default member.
    let dts = dimensions_dts();
    let instance = load("instance/dimensional-invalid-default.xml");
    assert_only(&instance, &dts, "xbrl-validate:dimension-default-stated");
}

#[test]
fn missing_all_hypercube_dimension_is_reported() {
    // §2.3: ProductRevenue's all hypercube includes the typed PeriodDimension,
    // and its context states no member for it.
    let dts = dimensions_dts();
    let instance = load("instance/dimensional-invalid-hypercube.xml");
    assert_only(&instance, &dts, "xbrl-validate:dimension-hypercube-invalid");
}

// --- Hypercube variants (closed, contextElement, notAll) -----------------

fn wrap(context: &str, fact: &str) -> String {
    format!(
        r#"<x:xbrl xmlns:x="http://www.xbrl.org/2003/instance"
        xmlns:link="http://www.xbrl.org/2003/linkbase"
        xmlns:xlink="http://www.w3.org/1999/xlink"
        xmlns:xbrldi="http://www.xbrl.org/2006/xbrldi"
        xmlns:iso="http://www.xbrl.org/2003/iso4217"
        xmlns:ex="http://example.com/dimensions">
  <link:schemaRef xlink:type="simple" xlink:href="example-dimensions.xsd"/>
  {context}
  <x:unit id="usd"><x:measure>iso:USD</x:measure></x:unit>
  {fact}
</x:xbrl>"#
    )
}

fn context(id: &str, segment: &str, scenario: &str) -> String {
    format!(
        r#"<x:context id="{id}">
    <x:entity><x:identifier scheme="http://example.com/entity">ACME</x:identifier>{segment}</x:entity>
    <x:period><x:startDate>2025-01-01</x:startDate><x:endDate>2025-12-31</x:endDate></x:period>
    {scenario}
  </x:context>"#
    )
}

fn segment(inner: &str) -> String {
    format!("<x:segment>{inner}</x:segment>")
}

fn scenario(inner: &str) -> String {
    format!("<x:scenario>{inner}</x:scenario>")
}

fn explicit(dimension: &str, member: &str) -> String {
    format!(
        r#"<xbrldi:explicitMember dimension="ex:{dimension}">ex:{member}</xbrldi:explicitMember>"#
    )
}

fn typed(dimension: &str, element: &str) -> String {
    format!(
        r#"<xbrldi:typedMember dimension="ex:{dimension}"><ex:{element}/></xbrldi:typedMember>"#
    )
}

fn parse(xml: &str) -> Instance {
    parse_instance(xml.as_bytes(), Limits::default()).expect("variant must parse")
}

#[test]
fn closed_hypercube_prohibits_dimensions_it_does_not_declare() {
    // §2.4: ProductRevenue's `all` use is closed="true", so stating a
    // dimension the hypercube does not declare is prohibited. Two contexts of
    // the same hypercube (Gadgets, AllProducts) supply both dimensions.
    let dts = dimensions_dts();
    let c1 = context(
        "c1",
        "",
        &scenario(&format!(
            "{}{}",
            explicit("ProductDimension", "Gadgets"),
            typed("PeriodDimension", "PeriodDomain")
        )),
    );
    let c2 = context(
        "c2",
        "",
        &scenario(&format!(
            "{}{}{}",
            explicit("ProductDimension", "Gadgets"),
            typed("PeriodDimension", "PeriodDomain"),
            explicit("AllRegions", "North")
        )),
    );
    let xml = wrap(
        &format!("{c1}{c2}"),
        r#"<ex:ProductRevenue contextRef="c1" unitRef="usd" decimals="0">100</ex:ProductRevenue>
  <ex:ProductRevenue contextRef="c2" unitRef="usd" decimals="0">200</ex:ProductRevenue>"#,
    );
    let instance = parse(&xml);
    let report = report(&instance, &dts);
    assert_eq!(
        ids(&report),
        [
            "xbrl-validate:dimension-undeclared",
            "xbrl-validate:dimension-hypercube-invalid"
        ],
        "{:?}",
        report.findings()
    );
    assert!(
        report.findings()[1].message().contains("closed hypercube"),
        "{}",
        report.findings()[1]
    );
}

#[test]
fn a_dimension_stated_outside_the_hypercube_context_element_has_no_value_here() {
    // Dimensions 1.0 §2.7 / §3.1.4.1: a default applies only when the context
    // does not report the dimension at all. A dimension reported in the wrong
    // container is still reported, so it cannot fall back to its default.
    let dts = dimensions_dts();
    let ctx = context(
        "c",
        &segment(&explicit("ProductDimension", "Gadgets")),
        &scenario(&typed("PeriodDimension", "PeriodDomain")),
    );
    let xml = wrap(
        &ctx,
        r#"<ex:ProductRevenue contextRef="c" unitRef="usd" decimals="0">100</ex:ProductRevenue>"#,
    );
    let report = report(&parse(&xml), &dts);
    let invalid: Vec<&str> = report
        .findings()
        .iter()
        .filter(|f| f.rule().as_str() == "xbrl-validate:dimension-hypercube-invalid")
        .map(|f| f.message())
        .collect();
    assert_eq!(
        invalid.len(),
        1,
        "ProductDimension is stated in segment, not the scenario use: {:?}",
        report.findings()
    );
    assert!(invalid[0].contains("ProductDimension"), "{:?}", invalid);
}

#[test]
fn notall_does_not_match_a_dimension_stated_outside_its_context_element() {
    // The open notAll use requires ProductDimension in the segment. Stating it
    // only in the scenario must not be read as the segment default.
    let dts = dimensions_dts();
    let ctx = context("c", "", &scenario(&explicit("ProductDimension", "Gadgets")));
    let xml = wrap(
        &ctx,
        r#"<ex:SegmentProductRevenue contextRef="c" unitRef="usd" decimals="0">40</ex:SegmentProductRevenue>"#,
    );
    let report = report(&parse(&xml), &dts);
    assert!(
        !report.has_rule("xbrl-validate:dimension-hypercube-invalid"),
        "the segment holds no product member: {:?}",
        report.findings()
    );
}

#[test]
fn member_outside_the_hypercube_context_element_is_reported() {
    // c1 states both members in segment, so the all use's scenario has no
    // typed PeriodDimension value (no default exists for a typed dimension).
    // c2 states ProductDimension in scenario too; a dimension reported outside
    // the use's contextElement cannot fall back to its default, so both
    // dimensions are missing in the scenario use and two findings are expected.
    let dts = dimensions_dts();
    let c1 = context(
        "c1",
        &segment(&format!(
            "{}{}",
            explicit("ProductDimension", "Gadgets"),
            typed("PeriodDimension", "PeriodDomain")
        )),
        "",
    );
    let c2 = context(
        "c2",
        "",
        &scenario(&format!(
            "{}{}",
            explicit("ProductDimension", "Gadgets"),
            typed("PeriodDimension", "PeriodDomain")
        )),
    );
    let xml = wrap(
        &format!("{c1}{c2}"),
        r#"<ex:ProductRevenue contextRef="c1" unitRef="usd" decimals="0">100</ex:ProductRevenue>
  <ex:ProductRevenue contextRef="c2" unitRef="usd" decimals="0">200</ex:ProductRevenue>"#,
    );
    let instance = parse(&xml);
    let report = report(&instance, &dts);
    let context_element: Vec<&str> = report
        .findings()
        .iter()
        .filter(|finding| finding.message().contains("requires"))
        .map(|finding| finding.message())
        .collect();
    assert!(
        ids(&report)
            .iter()
            .all(|id| id == "xbrl-validate:dimension-hypercube-invalid"),
        "{:?}",
        report.findings()
    );
    assert_eq!(context_element.len(), 2, "{:?}", report.findings());
    assert!(
        context_element[0].contains("ProductDimension"),
        "{:?}",
        context_element
    );
    assert!(
        context_element[1].contains("PeriodDimension"),
        "{:?}",
        context_element
    );
}

#[test]
fn notall_hypercube_accepts_a_context_outside_its_combination() {
    // Dimensions 1.0 §2.3.1 / §3.1.2 Figure 3: a notAll hypercube declares a
    // combination that is *prohibited*. A context that does not match it makes
    // the negated hypercube invalid and the primary item valid, so no
    // dimension-hypercube-invalid finding may be emitted.
    let dts = dimensions_dts();
    let ctx = context("c", "", "");
    let xml = wrap(
        &ctx,
        r#"<ex:SegmentRevenue contextRef="c" unitRef="usd" decimals="0">40</ex:SegmentRevenue>"#,
    );
    let report = report(&parse(&xml), &dts);
    assert!(
        !report.has_rule("xbrl-validate:dimension-hypercube-invalid"),
        "notAll combination not matched: {:?}",
        report.findings()
    );
}

#[test]
fn notall_hypercube_rejects_a_context_matching_its_combination() {
    // Dimensions 1.0 §2.3.1 / §3.1.2 Figure 3: matching the declared notAll
    // combination makes the negated hypercube valid, so the fact is invalid.
    // RegionDimension is also xbrldt:usable=false, so the context carries its
    // own member finding; the fact must additionally be reported.
    let dts = dimensions_dts();
    let ctx = context("c", &segment(&explicit("RegionDimension", "South")), "");
    let xml = wrap(
        &ctx,
        r#"<ex:SegmentRevenue contextRef="c" unitRef="usd" decimals="0">40</ex:SegmentRevenue>"#,
    );
    let report = report(&parse(&xml), &dts);
    assert!(
        report.has_rule("xbrl-validate:dimension-hypercube-invalid"),
        "notAll combination matched: {:?}",
        report.findings()
    );
    assert!(report.has_rule("xbrl-validate:dimension-member-invalid"));
}

#[test]
fn a_usable_false_notall_dimension_makes_every_fact_invalid() {
    // §2.1 / §2.4: SegmentRevenue's notAll hypercube declares only
    // RegionDimension, and that use marks it xbrldt:usable="false". No context
    // can therefore be dimensionally valid for SegmentRevenue, whether it
    // states South (a domain member) or North (the region default).
    let dts = dimensions_dts();
    for member in ["South", "North"] {
        let ctx = context("c", &segment(&explicit("RegionDimension", member)), "");
        let xml = wrap(
            &ctx,
            r#"<ex:SegmentRevenue contextRef="c" unitRef="usd" decimals="0">40</ex:SegmentRevenue>"#,
        );
        let instance = parse(&xml);
        let report = report(&instance, &dts);
        assert_eq!(
            ids(&report),
            [
                "xbrl-validate:dimension-member-invalid",
                "xbrl-validate:dimension-hypercube-invalid"
            ],
            "{member}: unusable context member plus the matched notAll combination: {:?}",
            report.findings()
        );
    }
}

#[test]
fn a_usable_false_dimension_is_rejected_even_when_in_its_domain() {
    // §2.1: RegionDimension's domain contains East only via a usable="false"
    // path and South directly, but the dimension itself is unusable in the
    // hypercube that declares it. Stating it is reported on the context, not
    // inferred from the domain tree.
    let dts = dimensions_dts();
    let ctx = context("c", &segment(&explicit("RegionDimension", "South")), "");
    let xml = wrap(
        &ctx,
        r#"<ex:SegmentRevenue contextRef="c" unitRef="usd" decimals="0">40</ex:SegmentRevenue>"#,
    );
    let instance = parse(&xml);
    let report = dimensions_only().validate(&instance, Some(&dts));
    assert_eq!(
        ids(&report),
        [
            "xbrl-validate:dimension-member-invalid",
            "xbrl-validate:dimension-hypercube-invalid"
        ],
        "{:?}",
        report.findings()
    );
    assert!(
        report.findings()[0].message().contains("usable"),
        "{}",
        report.findings()[0]
    );
}

// --- Default members in hypercube matching (§2.7, §3.1.4.1) --------------

#[test]
fn notall_open_hypercube_matches_an_unstated_default_member() {
    // §3.1.4.1: a dimension not reported takes its default member. The open
    // negative hypercube prohibits ProductDimension=AllProducts, so a context
    // that states no product member must make the fact invalid.
    let dts = dimensions_dts();
    let ctx = context("c", "", "");
    let xml = wrap(
        &ctx,
        r#"<ex:SegmentProductRevenue contextRef="c" unitRef="usd" decimals="0">40</ex:SegmentProductRevenue>"#,
    );
    let report = report(&parse(&xml), &dts);
    assert!(
        report.has_rule("xbrl-validate:dimension-hypercube-invalid"),
        "unstated default must be inferred for notAll matching: {:?}",
        report.findings()
    );
}

#[test]
fn notall_open_hypercube_still_matches_with_an_extra_dimension() {
    // WGN 2015-03-25 §3.3: an open negative hypercube applies even when the
    // context carries dimensions the hypercube does not declare.
    let dts = dimensions_dts();
    let ctx = context("c", &segment(&explicit("ProductDimension", "Gadgets")), "");
    let ctx2 = context(
        "c2",
        &segment(&format!(
            "{}{}",
            explicit("ProductDimension", "Gadgets"),
            typed("PeriodDimension", "PeriodDomain")
        )),
        "",
    );
    let xml = wrap(
        &format!("{ctx}{ctx2}"),
        r#"<ex:SegmentProductRevenue contextRef="c" unitRef="usd" decimals="0">40</ex:SegmentProductRevenue>
  <ex:SegmentProductRevenue contextRef="c2" unitRef="usd" decimals="0">50</ex:SegmentProductRevenue>"#,
    );
    let report = report(&parse(&xml), &dts);
    let invalid: Vec<&str> = report
        .findings()
        .iter()
        .filter(|f| f.rule().as_str() == "xbrl-validate:dimension-hypercube-invalid")
        .map(|f| f.message())
        .collect();
    assert_eq!(
        invalid.len(),
        2,
        "open notAll must match both contexts: {:?}",
        report.findings()
    );
}

#[test]
fn notall_closed_hypercube_does_not_match_with_an_extra_dimension() {
    // WGN 2015-03-25 §3.3: a closed negative hypercube is not matched by a
    // context that states an undeclared dimension; no closed violation is
    // charged either, because the negated hypercube is valid.
    let dts = dimensions_dts();
    let ctx = context(
        "c",
        &segment(&format!(
            "{}{}",
            explicit("ProductDimension", "Gadgets"),
            typed("PeriodDimension", "PeriodDomain")
        )),
        "",
    );
    let xml = wrap(
        &ctx,
        r#"<ex:ClosedSegmentProductRevenue contextRef="c" unitRef="usd" decimals="0">40</ex:ClosedSegmentProductRevenue>"#,
    );
    let report = report(&parse(&xml), &dts);
    assert!(
        !report.has_rule("xbrl-validate:dimension-hypercube-invalid"),
        "closed notAll cannot match a context with an extra dimension: {:?}",
        report.findings()
    );
}

#[test]
fn notall_closed_hypercube_matches_its_exact_combination() {
    let dts = dimensions_dts();
    let ctx = context("c", &segment(&explicit("ProductDimension", "Gadgets")), "");
    let xml = wrap(
        &ctx,
        r#"<ex:ClosedSegmentProductRevenue contextRef="c" unitRef="usd" decimals="0">40</ex:ClosedSegmentProductRevenue>"#,
    );
    let report = report(&parse(&xml), &dts);
    assert!(
        report.has_rule("xbrl-validate:dimension-hypercube-invalid"),
        "closed notAll matches its declared combination: {:?}",
        report.findings()
    );
}

// --- Duplicate detection -------------------------------------------------

#[test]
fn identical_dimensional_contexts_are_inconsistent_duplicates() {
    // XBRL 2.1 §4.6: contexts with the same entity, period and dimensions are
    // s-equal regardless of the context ID, the source offsets or the prefixes
    // used to spell the same expanded names. Two facts with different values
    // in them are inconsistent duplicates.
    let dts = dimensions_dts();
    let c1 = context(
        "c1",
        "",
        &scenario(&format!(
            "{}{}",
            explicit("ProductDimension", "Gadgets"),
            typed("PeriodDimension", "PeriodDomain")
        )),
    );
    let c2 = context(
        "c2",
        "",
        &scenario(&format!(
            "{}{}",
            explicit("ProductDimension", "Gadgets"),
            typed("PeriodDimension", "PeriodDomain")
        )),
    );
    let xml = wrap(
        &format!("{c1}{c2}"),
        r#"<ex:ProductRevenue contextRef="c1" unitRef="usd" decimals="0">100</ex:ProductRevenue>
  <ex:ProductRevenue contextRef="c2" unitRef="usd" decimals="0">200</ex:ProductRevenue>"#,
    );
    let report = report(&parse(&xml), &dts);
    assert!(
        report.has_rule("xbrl-validate:duplicate-inconsistent"),
        "identical dimensional contexts must be inconsistent duplicates: {:?}",
        report.findings()
    );
}

#[test]
fn prefix_aliases_do_not_change_duplicate_identity() {
    // Dimensions 1.0 §4: prefixes in @dimension and explicit-member content
    // must be normalised to expanded names, so two contexts using different
    // prefixes for the same namespace remain s-equal.
    let dts = dimensions_dts();
    let c1 = context(
        "c1",
        "",
        &scenario(&explicit("ProductDimension", "Gadgets")),
    );
    let aliased = r#"<x:scenario><xbrldi:explicitMember xmlns:p="http://example.com/dimensions" dimension="p:ProductDimension">p:Gadgets</xbrldi:explicitMember></x:scenario>"#;
    let c2 = context("c2", "", aliased);
    let xml = wrap(
        &format!("{c1}{c2}"),
        r#"<ex:ProductRevenue contextRef="c1" unitRef="usd" decimals="0">100</ex:ProductRevenue>
  <ex:ProductRevenue contextRef="c2" unitRef="usd" decimals="0">200</ex:ProductRevenue>"#,
    );
    let report = report(&parse(&xml), &dts);
    assert!(
        report.has_rule("xbrl-validate:duplicate-inconsistent"),
        "lexical prefix aliases must not change the aspect key: {:?}",
        report.findings()
    );
}

#[test]
fn typed_member_content_changes_duplicate_identity() {
    let dts = dimensions_dts();
    let typed_value = |value: &str| {
        format!(
            r#"<xbrldi:typedMember dimension="ex:PeriodDimension"><ex:PeriodDomain>{value}</ex:PeriodDomain></xbrldi:typedMember>"#
        )
    };
    let c1 = context("c1", "", &scenario(&typed_value("2025-01-01")));
    let c2 = context("c2", "", &scenario(&typed_value("2025-12-31")));
    let xml = wrap(
        &format!("{c1}{c2}"),
        r#"<ex:ProductRevenue contextRef="c1" unitRef="usd" decimals="0">100</ex:ProductRevenue>
  <ex:ProductRevenue contextRef="c2" unitRef="usd" decimals="0">200</ex:ProductRevenue>"#,
    );
    let report = report(&parse(&xml), &dts);
    assert!(
        !report.has_rule("xbrl-validate:duplicate-inconsistent"),
        "typed member values are part of the aspect set: {:?}",
        report.findings()
    );
}

#[test]
fn facts_that_differ_only_by_dimension_are_not_duplicates() {
    // Two contexts that are s-equal except for the stated member are different
    // aspect sets (Dimensions 1.0 §2), so their facts are not duplicates even
    // when the values disagree.
    let dts = dimensions_dts();
    let c1 = context(
        "c1",
        "",
        &scenario(&format!(
            "{}{}",
            explicit("ProductDimension", "Gadgets"),
            typed("PeriodDimension", "PeriodDomain")
        )),
    );
    let c2 = context(
        "c2",
        "",
        &scenario(&format!(
            "{}{}",
            explicit("ProductDimension", "East"),
            typed("PeriodDimension", "PeriodDomain")
        )),
    );
    let xml = wrap(
        &format!("{c1}{c2}"),
        r#"<ex:ProductRevenue contextRef="c1" unitRef="usd" decimals="0">100</ex:ProductRevenue>
  <ex:ProductRevenue contextRef="c2" unitRef="usd" decimals="0">200</ex:ProductRevenue>"#,
    );
    let instance = parse(&xml);
    let report = report(&instance, &dts);
    assert!(
        !report.has_rule("xbrl-validate:duplicate-inconsistent"),
        "s-equal dimensional contexts are duplicates: {:?}",
        report.findings()
    );
}

#[test]
fn facts_in_contexts_with_different_members_are_not_duplicates() {
    let dts = dimensions_dts();
    let c1 = context(
        "c1",
        "",
        &scenario(&format!(
            "{}{}",
            explicit("ProductDimension", "Gadgets"),
            typed("PeriodDimension", "PeriodDomain")
        )),
    );
    let c2 = context(
        "c2",
        "",
        &scenario(&format!(
            "{}{}",
            explicit("ProductDimension", "Widgets"),
            typed("PeriodDimension", "PeriodDomain")
        )),
    );
    let xml = wrap(
        &format!("{c1}{c2}"),
        r#"<ex:ProductRevenue contextRef="c1" unitRef="usd" decimals="0">100</ex:ProductRevenue>
  <ex:ProductRevenue contextRef="c2" unitRef="usd" decimals="0">200</ex:ProductRevenue>"#,
    );
    let instance = parse(&xml);
    let report = report(&instance, &dts);
    assert!(
        !report.has_rule("xbrl-validate:duplicate-inconsistent"),
        "{:?}",
        report.findings()
    );
    // Widgets is in the domain but its domain-member arc is usable="false".
    assert!(report.has_rule("xbrl-validate:dimension-member-invalid"));
}

// --- Fail-closed paths ---------------------------------------------------

#[test]
fn dimension_checks_without_a_dts_are_unsupported_not_green() {
    let instance = load("instance/dimensional-valid.xml");
    let report = Validator::default().validate(&instance, None);
    assert!(report.has_rule("xbrl-validate:unsupported"));
    assert!(!report.is_clean());
}

#[test]
fn non_member_extension_content_is_still_unsupported() {
    // The blanket "extension content" rule is gone for xbrldi members only;
    // any other preserved extension element still fails closed.
    let dts = dimensions_dts();
    let xml = wrap(
        &context("c", &segment("<ex:region>West</ex:region>"), ""),
        r#"<ex:SegmentRevenue contextRef="c" unitRef="usd" decimals="0">40</ex:SegmentRevenue>"#,
    );
    let instance = parse(&xml);
    let report = report(&instance, &dts);
    assert!(
        report.has_rule("xbrl-validate:unsupported"),
        "{:?}",
        report.findings()
    );
    assert!(!report.is_clean());
}

#[test]
fn complex_typed_member_with_blank_direct_text_is_unsupported() {
    // A typed member's content is typed by an XML Schema type this DTS does not
    // load. A child element with whitespace-only direct text is still content;
    // it must fail closed, never be certified as valid.
    let dts = dimensions_dts();
    let typed = r#"<xbrldi:typedMember dimension="ex:PeriodDimension"><ex:PeriodDomain>  <ex:child>2025</ex:child>  </ex:PeriodDomain></xbrldi:typedMember>"#;
    let xml = wrap(
        &context("c", "", &scenario(typed)),
        r#"<ex:ProductRevenue contextRef="c" unitRef="usd" decimals="0">100</ex:ProductRevenue>"#,
    );
    let report = report(&parse(&xml), &dts);
    assert!(
        report.has_rule("xbrl-validate:unsupported"),
        "complex typed value must fail closed: {:?}",
        report.findings()
    );
}

#[test]
fn empty_typed_member_of_non_string_type_is_unsupported_not_valid() {
    let dts = DtsBuilder::new(fixtures().join("taxonomy"))
        .expect("builder")
        .discover("example-dimensions-nonstring.xsd")
        .expect("authored non-string DTS must load");
    let xml = r#"<x:xbrl xmlns:x="http://www.xbrl.org/2003/instance"
        xmlns:xbrldi="http://www.xbrl.org/2006/xbrldi"
        xmlns:link="http://www.xbrl.org/2003/linkbase"
        xmlns:xlink="http://www.w3.org/1999/xlink"
        xmlns:ex="http://example.com/nonstring-dimensions">
  <link:schemaRef xlink:type="simple" xlink:href="example-dimensions-nonstring.xsd"/>
  <x:context id="c"><x:entity><x:identifier scheme="http://example.com/entity">ACME</x:identifier>
    <x:segment><xbrldi:typedMember dimension="ex:NonStringDimension"><ex:NonStringDomain/></xbrldi:typedMember></x:segment>
  </x:entity><x:period><x:startDate>2025-01-01</x:startDate><x:endDate>2025-12-31</x:endDate></x:period></x:context>
  <ex:Revenue contextRef="c">100</ex:Revenue>
</x:xbrl>"#;
    let report = report(&parse(xml), &dts);
    assert!(
        report.has_rule("xbrl-validate:unsupported"),
        "empty non-string typed value cannot be declared valid: {:?}",
        report.findings()
    );
}

#[test]
fn unprefixed_qname_uses_the_in_scope_default_namespace() {
    // XSD 1.0 Part 1 §3.15.3 (QName interpretation): an unprefixed QName value
    // takes the in-scope default namespace when one is present. Two unprefixed
    // dimensions under different default namespaces must therefore be distinct
    // aspects, not a "stated twice" parse error.
    let a = context(
        "c",
        &segment(
            r#"<xbrldi:explicitMember xmlns="http://example.com/other" dimension="ProductDimension">ex:Gadgets</xbrldi:explicitMember>"#,
        ),
        "",
    );
    let xml = wrap(
        &a,
        r#"<ex:SegmentRevenue contextRef="c" unitRef="usd" decimals="0">40</ex:SegmentRevenue>"#,
    );
    let instance = parse(&xml);
    assert_eq!(
        instance.contexts[0].dimensions.len(),
        1,
        "the unprefixed dimension must be parsed once"
    );
    assert_eq!(
        instance.contexts[0].dimensions[0].dimension.namespace(),
        "http://example.com/other",
        "default namespace applies to an unprefixed QName value"
    );
}

#[test]
fn dimension_and_duplicate_findings_are_deterministic_across_runs() {
    let dts = dimensions_dts();
    let instance = load("instance/dimensional-invalid-member.xml");
    let first = report(&instance, &dts);
    for _ in 0..8 {
        assert_eq!(first.findings(), report(&instance, &dts).findings());
    }
}

#[test]
fn numeric_facts_still_use_their_declared_accuracy() {
    // Guard: the dimensions family must not disturb structural checks.
    let dts = dimensions_dts();
    let instance = load("instance/dimensional-valid.xml");
    assert_eq!(instance.facts[0].accuracy, Some(Accuracy::Decimals(0)));
    assert!(report(&instance, &dts).is_clean());
}

#[test]
fn every_dimensions_rule_id_is_documented_and_unique() {
    use std::collections::HashSet;
    let all: HashSet<&str> = xbrl_validate::rules::ALL.iter().copied().collect();
    assert_eq!(all.len(), xbrl_validate::rules::ALL.len(), "duplicate id");
    for rule in RULES {
        assert!(all.contains(rule), "{rule} is not in rules::ALL");
    }
}
