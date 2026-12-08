//! End-to-end runs of the authored smoke suite in `fixtures/conformance-smoke`.
//!
//! The suite is `authored` (see `fixtures/conformance-smoke/README.md`); it
//! exercises exactly one variation per outcome path and asserts not only the
//! status but the rule ids and expected codes, so a silent change in mapping
//! fails the test.

use std::path::{Path, PathBuf};

use xbrl_conformance::{Status, SuiteReport, run_suite, run_suite_with_index};

fn smoke_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/conformance-smoke")
}

fn run() -> SuiteReport {
    run_suite(smoke_dir()).expect("smoke suite runs")
}

fn ids(case: &xbrl_conformance::CaseOutcome) -> Vec<&str> {
    case.actual.iter().map(String::as_str).collect()
}

#[test]
fn smoke_suite_counts_are_exact() {
    let report = run();
    assert_eq!(report.total(), 6, "{:?}", report.cases);
    assert_eq!(report.passed(), 2, "{:?}", report.cases);
    assert_eq!(report.failed(), 1, "{:?}", report.cases);
    assert_eq!(report.unsupported(), 1, "{:?}", report.cases);
    assert_eq!(report.errored(), 2, "{:?}", report.cases);
    // Two errored variations exist, so the run is not clean by construction and
    // is_clean() must say so.
    assert!(!report.is_clean());
    assert_eq!(
        report.root,
        std::fs::canonicalize(smoke_dir()).expect("canonical")
    );
}

#[test]
fn passing_case_reports_no_findings() {
    let report = run();
    let case = report.case("pass.xml#smoke-pass#0").expect("pass case");
    assert_eq!(case.status, Status::Passed);
    assert_eq!(case.status.as_str(), "passed");
    assert!(case.expected.is_empty(), "{case:?}");
    assert!(case.actual.is_empty(), "{case:?}");
    assert_eq!(case.testcase.as_deref(), Some("pass.xml"));
    assert_eq!(case.instance.as_deref(), Some("dts/pass-instance.xml"));
}

#[test]
fn error_code_case_passes_when_the_mapped_rule_fires() {
    let report = run();
    let case = report
        .case("fail.xml#smoke-resolved-reference#0")
        .expect("fail case");
    assert_eq!(case.status, Status::Passed);
    assert_eq!(case.expected, ["xbrl:idUnresolved"]);
    assert_eq!(ids(case), ["xbrl-validate:unresolved-reference"]);
}

#[test]
fn contradicting_expectation_is_reported_failed() {
    let report = run();
    let case = report
        .case("expected-failure.xml#smoke-failed-outcome#0")
        .expect("failed case");
    assert_eq!(case.status, Status::Failed);
    assert!(case.actual.is_empty(), "the SDK reported nothing: {case:?}");
    assert_eq!(case.expected, ["xbrl:idUnresolved"]);
}

#[test]
fn unmapped_error_code_is_unsupported_never_passed() {
    let report = run();
    let case = report
        .case("unsupported.xml#smoke-unsupported#0")
        .expect("unsupported case");
    assert_eq!(case.status, Status::Unsupported);
    assert_eq!(ids(case), ["xbrl-conformance:unsupported-error-code"]);
    assert_eq!(
        case.expected,
        ["xbrldie:PrimaryItemDimensionallyInvalidError"]
    );
}

#[test]
fn malformed_testcase_is_errored_with_its_rule() {
    let report = run();
    let case = report
        .case("errored.xml#smoke-errored#0")
        .expect("errored case");
    assert_eq!(case.status, Status::Errored);
    assert_eq!(ids(case), ["xbrl-xml:malformed"]);
    assert!(case.expected.is_empty());
    assert_eq!(case.testcase.as_deref(), Some("errored.xml"));
}

#[test]
fn empty_error_expectation_is_errored_never_passed() {
    // The instance is clean; an empty `<error>` names no code, so it must not be
    // read as "<result/>" (which would report this case passed).
    let report = run();
    let case = report
        .case("empty-expectation.xml#smoke-empty-expectation#0")
        .expect("empty expectation case");
    assert_eq!(case.status, Status::Errored);
    assert_eq!(ids(case), ["xbrl-conformance:empty-expectation"]);
    assert!(case.expected.is_empty(), "{case:?}");
}

#[test]
fn case_order_and_content_are_deterministic() {
    let first = run();
    let second = run();
    assert_eq!(first, second);
    let order: Vec<&str> = first.cases.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        order,
        [
            "pass.xml#smoke-pass#0",
            "fail.xml#smoke-resolved-reference#0",
            "expected-failure.xml#smoke-failed-outcome#0",
            "unsupported.xml#smoke-unsupported#0",
            "empty-expectation.xml#smoke-empty-expectation#0",
            "errored.xml#smoke-errored#0",
        ]
    );
}

#[test]
fn explicit_limits_make_the_same_run() {
    let report = run_suite_with_index(smoke_dir(), "testcases.xml", &Default::default())
        .expect("explicit index");
    assert_eq!(report, run());
}
