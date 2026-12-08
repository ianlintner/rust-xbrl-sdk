//! Negative tests: path confinement, suite limits and unusable roots.
//!
//! Every scratch suite lives under the run's `TMPDIR` (`CARGO_TARGET_TMPDIR`
//! when cargo runs the test); it is removed when the test's fixture is dropped.
//! Every limit and confinement case is driven through the public runner
//! (`run_suite` / `run_suite_with_index`), so the assertion covers the code path
//! a suite actually takes, not only a parser in isolation.

use std::fs;
use std::path::{Path, PathBuf};

use xbrl_conformance::{Status, SuitesLimits, rules, run_suite, run_suite_with_index};

struct Scratch {
    root: PathBuf,
}

impl Scratch {
    /// Creates `<tmp>/<name>/suite` (with `suite/dts`) and `<tmp>/<name>/outside.xml`;
    /// the suite root is canonicalized afterwards.
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().join(format!("xbrl-conf-it-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("suite/dts")).expect("suite tree");
        fs::write(base.join("outside.xml"), "<x/>").expect("outside file");
        fs::write(base.join("suite/dts/smoke.xsd"), SMOKE_XSD).expect("schema");
        fs::write(base.join("suite/dts/pass-instance.xml"), PASS_INSTANCE).expect("instance");
        Self {
            root: fs::canonicalize(base.join("suite")).expect("canonical suite root"),
        }
    }

    fn suite(&self) -> &Path {
        &self.root
    }

    fn write(&self, rel: &str, content: &str) {
        let path = self.root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("parent dir");
        }
        fs::write(path, content).expect("write fixture");
    }

    fn run(&self) -> xbrl_conformance::SuiteReport {
        run_suite(self.suite()).expect("suite runs")
    }

    fn run_with(
        &self,
        limits: &SuitesLimits,
    ) -> Result<xbrl_conformance::SuiteReport, xbrl_core::diagnostic::Diagnostic> {
        run_suite_with_index(self.suite(), "testcases.xml", limits)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Some(base) = self.root.parent() {
            let _ = fs::remove_dir_all(base);
        }
    }
}

const SMOKE_XSD: &str = r#"<?xml version="1.0"?>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"
           targetNamespace="http://example.com/conformance-smoke"
           elementFormDefault="qualified">
  <xs:element name="Amount" id="Amount" type="xs:decimal"
              xbrli:periodType="instant"
              xmlns:xbrli="http://www.xbrl.org/2003/instance"/>
</xs:schema>"#;

const PASS_INSTANCE: &str = r#"<?xml version="1.0"?>
<x:xbrl xmlns:x="http://www.xbrl.org/2003/instance"
        xmlns:link="http://www.xbrl.org/2003/linkbase"
        xmlns:xlink="http://www.w3.org/1999/xlink"
        xmlns:smoke="http://example.com/conformance-smoke">
  <link:schemaRef xlink:type="simple" xlink:href="smoke.xsd"/>
  <x:context id="c1">
    <x:entity><x:identifier scheme="http://example.com/entity">ACME</x:identifier></x:entity>
    <x:period><x:instant>2025-12-31</x:instant></x:period>
  </x:context>
  <smoke:Amount contextRef="c1" decimals="0">42</smoke:Amount>
</x:xbrl>"#;

const UNRESOLVED_INSTANCE: &str = r#"<?xml version="1.0"?>
<x:xbrl xmlns:x="http://www.xbrl.org/2003/instance"
        xmlns:link="http://www.xbrl.org/2003/linkbase"
        xmlns:xlink="http://www.w3.org/1999/xlink"
        xmlns:smoke="http://example.com/conformance-smoke">
  <link:schemaRef xlink:type="simple" xlink:href="smoke.xsd"/>
  <smoke:Amount contextRef="c-missing" decimals="0">42</smoke:Amount>
</x:xbrl>"#;

fn index(entries: &[&str]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\"?>\n<testcases xmlns=\"http://xbrl.org/2006/conformance\" name=\"neg\">\n",
    );
    for entry in entries {
        out.push_str(&format!("  <testcase uri=\"{entry}\"/>\n"));
    }
    out.push_str("</testcases>\n");
    out
}

fn testcase(instance: &str, schema: &str, result: &str) -> String {
    testcase_with(&format!("<schema>{schema}</schema>"), instance, result)
}

/// A testcase whose `<data>` body is `data` verbatim.
fn testcase_with(data: &str, instance: &str, result: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<testcase xmlns=\"http://xbrl.org/2006/conformance\" name=\"neg-case\">\n  <data>\n    {data}\n    <instance>{instance}</instance>\n  </data>\n  <result>{result}</result>\n</testcase>\n"
    )
}

fn only_case(report: &xbrl_conformance::SuiteReport) -> &xbrl_conformance::CaseOutcome {
    assert_eq!(report.total(), 1, "{:?}", report.cases);
    &report.cases[0]
}

fn actual(report: &xbrl_conformance::SuiteReport) -> Vec<&str> {
    only_case(report)
        .actual
        .iter()
        .map(String::as_str)
        .collect()
}

#[test]
fn index_reference_escaping_the_suite_is_errored() {
    let scratch = Scratch::new("index-escape");
    scratch.write("testcases.xml", &index(&["../outside.xml"]));
    let report = scratch.run();
    assert_eq!(report.errored(), 1);
    assert_eq!(actual(&report), [rules::PATH_ESCAPE]);
    assert!(!report.is_clean());
}

#[test]
fn index_reference_with_remote_scheme_is_errored() {
    let scratch = Scratch::new("index-remote");
    scratch.write(
        "testcases.xml",
        &index(&["https://www.xbrl.org/suite/case.xml"]),
    );
    let report = scratch.run();
    assert_eq!(actual(&report), [rules::REMOTE_URI]);
}

#[test]
fn absolute_index_reference_is_refused() {
    let scratch = Scratch::new("index-absolute");
    scratch.write("testcases.xml", &index(&["/etc/passwd"]));
    let report = scratch.run();
    assert_eq!(report.errored(), 1);
    assert_eq!(actual(&report), [rules::PATH_ESCAPE]);
}

#[test]
fn instance_reference_escaping_the_suite_is_errored() {
    let scratch = Scratch::new("instance-escape");
    scratch.write(
        "case.xml",
        &testcase("../../../outside.xml", "dts/smoke.xsd", ""),
    );
    scratch.write("testcases.xml", &index(&["case.xml"]));
    let report = scratch.run();
    assert_eq!(report.errored(), 1);
    assert_eq!(actual(&report), [rules::PATH_ESCAPE]);
}

#[test]
fn schema_reference_escaping_the_suite_is_errored() {
    let scratch = Scratch::new("schema-escape");
    scratch.write(
        "case.xml",
        &testcase("dts/pass-instance.xml", "../../outside.xsd", ""),
    );
    scratch.write("testcases.xml", &index(&["case.xml"]));
    let report = scratch.run();
    let case = only_case(&report);
    // The schema resolves inside the suite, so the variation is decided:
    // unsupported (the DTS cannot be loaded), carrying the escape diagnostic.
    assert_eq!(case.status, Status::Unsupported, "{case:?}");
    assert_eq!(actual(&report), [rules::PATH_ESCAPE, rules::UNDECIDED]);
    // A remote schemaRef in the instance fails the same way.
    let remote = PASS_INSTANCE.replace(
        "xlink:href=\"smoke.xsd\"",
        "xlink:href=\"https://www.xbrl.org/schema/xbrl-2.1.xsd\"",
    );
    scratch.write("dts/remote-instance.xml", &remote);
    scratch.write(
        "case.xml",
        &testcase_with("", "dts/remote-instance.xml", ""),
    );
    let report = scratch.run();
    assert_eq!(only_case(&report).status, Status::Unsupported);
    assert_eq!(actual(&report), [rules::REMOTE_URI, rules::UNDECIDED]);
}

#[test]
fn symlink_out_of_the_suite_is_refused() {
    let scratch = Scratch::new("symlink");
    let base = scratch.suite().parent().expect("base");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(base.join("outside.xml"), scratch.suite().join("link.xml"))
            .expect("symlink");
        scratch.write("case.xml", &testcase("link.xml", "dts/smoke.xsd", ""));
        scratch.write("testcases.xml", &index(&["case.xml"]));
        let report = scratch.run();
        assert_eq!(report.errored(), 1);
        assert_eq!(actual(&report), [rules::PATH_ESCAPE]);
    }
    #[cfg(not(unix))]
    {
        let _ = base;
    }
}

#[test]
fn missing_input_file_is_errored() {
    let scratch = Scratch::new("missing");
    scratch.write(
        "case.xml",
        &testcase("dts/no-such-instance.xml", "dts/smoke.xsd", ""),
    );
    scratch.write("testcases.xml", &index(&["case.xml"]));
    let report = scratch.run();
    assert_eq!(report.errored(), 1);
    assert_eq!(actual(&report), [rules::NOT_FOUND]);
}

#[test]
fn unloadable_schema_is_unsupported_not_errored() {
    let scratch = Scratch::new("dts-unloadable");
    scratch.write(
        "dts/broken.xsd",
        "<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\"><xs:import namespace=\"urn:x\" schemaLocation=\"missing.xsd\"/></xs:schema>",
    );
    scratch.write(
        "case.xml",
        &testcase("dts/pass-instance.xml", "dts/broken.xsd", ""),
    );
    scratch.write("testcases.xml", &index(&["case.xml"]));
    let report = scratch.run();
    let case = only_case(&report);
    assert_eq!(case.status, Status::Unsupported, "{case:?}");
    assert_eq!(actual(&report), [rules::UNDECIDED]);
    assert!(report.is_clean(), "unsupported is a decided outcome");
}

#[test]
fn missing_schema_is_unsupported_not_errored() {
    let scratch = Scratch::new("dts-missing");
    scratch.write(
        "case.xml",
        &testcase("dts/pass-instance.xml", "dts/no-such.xsd", ""),
    );
    scratch.write("testcases.xml", &index(&["case.xml"]));
    let report = scratch.run();
    assert_eq!(only_case(&report).status, Status::Unsupported);
    assert_eq!(actual(&report), [rules::NOT_FOUND, rules::UNDECIDED]);
}

#[test]
fn schema_ref_without_a_data_schema_resolves_against_the_instance() {
    // The testcase sits in `cases/`, the instance in `dts/`; the instance's
    // schemaRef `smoke.xsd` must resolve to `dts/smoke.xsd`, not
    // `cases/smoke.xsd`.
    let scratch = Scratch::new("instance-base");
    scratch.write(
        "cases/case.xml",
        &testcase_with("", "../dts/pass-instance.xml", ""),
    );
    scratch.write("testcases.xml", &index(&["cases/case.xml"]));
    let report = scratch.run();
    let case = only_case(&report);
    assert_eq!(case.status, Status::Passed, "{case:?}");
    assert!(case.actual.is_empty(), "{case:?}");
}

#[test]
fn every_schema_of_a_run_is_loaded() {
    let scratch = Scratch::new("multi-schema");
    scratch.write("dts/second.xsd", SMOKE_XSD);
    scratch.write(
        "dts/broken.xsd",
        "<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\"><xs:import namespace=\"urn:x\" schemaLocation=\"missing.xsd\"/></xs:schema>",
    );
    scratch.write(
        "case.xml",
        &testcase("dts/pass-instance.xml", "dts/second.xsd", ""),
    );
    scratch.write("testcases.xml", &index(&["case.xml"]));
    assert_eq!(only_case(&scratch.run()).status, Status::Passed);

    // A broken second schema is not silently ignored either.
    scratch.write(
        "case.xml",
        &testcase_with(
            "<schema>dts/second.xsd</schema><schema>dts/broken.xsd</schema>",
            "dts/pass-instance.xml",
            "",
        ),
    );
    let report = scratch.run();
    assert_eq!(only_case(&report).status, Status::Unsupported);
    assert_eq!(actual(&report), [rules::UNDECIDED]);
}

#[test]
fn schema_count_budget_is_unsupported() {
    let scratch = Scratch::new("schema-budget");
    scratch.write("dts/second.xsd", SMOKE_XSD);
    scratch.write(
        "case.xml",
        &testcase_with(
            "<schema>dts/smoke.xsd</schema><schema>dts/second.xsd</schema>",
            "dts/pass-instance.xml",
            "",
        ),
    );
    scratch.write("testcases.xml", &index(&["case.xml"]));
    let limits = SuitesLimits {
        max_schemas: 1,
        ..SuitesLimits::default()
    };
    let report = scratch.run_with(&limits).expect("runs");
    assert_eq!(only_case(&report).status, Status::Unsupported);
    assert_eq!(actual(&report), [rules::LIMIT_EXCEEDED, rules::UNDECIDED]);
}

#[test]
fn multiple_data_runs_are_errored_not_passed() {
    // The runner interprets exactly one `<data>` run; a testcase with two is a
    // structure it does not support, so it fails closed as one errored
    // variation rather than judging the first run against the result.
    let scratch = Scratch::new("multi-data");
    scratch.write(
        "case.xml",
        "<?xml version=\"1.0\"?>\n<testcase xmlns=\"http://xbrl.org/2006/conformance\" name=\"multi\">\n  <data><instance>dts/pass-instance.xml</instance></data>\n  <data><instance>dts/pass-instance.xml</instance></data>\n  <result/>\n</testcase>\n",
    );
    scratch.write("testcases.xml", &index(&["case.xml"]));
    let report = scratch.run();
    assert_eq!(report.errored(), 1, "{:?}", report.cases);
    assert_eq!(actual(&report), [rules::UNSUPPORTED_STRUCTURE]);
}

#[test]
fn index_entry_budget_is_a_suite_error() {
    let scratch = Scratch::new("index-budget");
    scratch.write(
        "case.xml",
        &testcase("dts/pass-instance.xml", "dts/smoke.xsd", ""),
    );
    scratch.write("testcases.xml", &index(&["case.xml", "case2.xml"]));
    let limits = SuitesLimits {
        max_index_entries: 1,
        ..SuitesLimits::default()
    };
    let error = scratch
        .run_with(&limits)
        .expect_err("entry budget must fail closed");
    assert_eq!(error.rule().as_str(), rules::LIMIT_EXCEEDED);
}

#[test]
fn testcase_budget_counts_documents_not_variations() {
    let scratch = Scratch::new("testcase-budget");
    // Two testcase documents, each with a single variation: the second document
    // exceeds `max_testcases = 1`.
    scratch.write(
        "case.xml",
        &testcase("dts/pass-instance.xml", "dts/smoke.xsd", ""),
    );
    scratch.write(
        "case2.xml",
        &testcase("dts/pass-instance.xml", "dts/smoke.xsd", ""),
    );
    scratch.write("testcases.xml", &index(&["case.xml", "case2.xml"]));
    let limits = SuitesLimits {
        max_testcases: 1,
        ..SuitesLimits::default()
    };
    let error = scratch
        .run_with(&limits)
        .expect_err("testcase budget must fail closed");
    assert_eq!(error.rule().as_str(), rules::LIMIT_EXCEEDED);

    // One document is within budget even though it is the same as the case that
    // would otherwise drive the count through variations.
    scratch.write("testcases.xml", &index(&["case.xml"]));
    let report = scratch.run_with(&limits).expect("one document fits");
    assert_eq!(report.passed(), 1);
}

#[test]
fn variation_budget_is_a_suite_error() {
    let scratch = Scratch::new("variation-budget");
    // Two instances in one run: the second variation exceeds the budget of one.
    let two_instances = "<?xml version=\"1.0\"?>\n<testcase xmlns=\"http://xbrl.org/2006/conformance\" name=\"two\">\n  <data><instance>dts/pass-instance.xml</instance><instance>dts/unresolved-instance.xml</instance></data>\n  <result/>\n</testcase>\n";
    scratch.write("case.xml", two_instances);
    scratch.write("dts/unresolved-instance.xml", UNRESOLVED_INSTANCE);
    scratch.write("testcases.xml", &index(&["case.xml"]));
    let limits = SuitesLimits {
        max_variations: 1,
        ..SuitesLimits::default()
    };
    let error = scratch
        .run_with(&limits)
        .expect_err("variation budget must fail closed");
    assert_eq!(error.rule().as_str(), rules::LIMIT_EXCEEDED);
}

#[test]
fn testcase_xml_token_limit_is_enforced_by_the_runner() {
    let scratch = Scratch::new("xml-token");
    scratch.write("testcases.xml", &index(&["case.xml"]));
    // Over-long character data inside the testcase: the bounded reader rejects
    // the document while the runner parses it, and the variation is errored.
    let long = "a".repeat(4096);
    scratch.write(
        "case.xml",
        &format!(
            "<?xml version=\"1.0\"?>\n<testcase xmlns=\"http://xbrl.org/2006/conformance\" name=\"long\">\n  <data><instance>dts/pass-instance.xml</instance></data>\n  <result><error>{long}</error></result>\n</testcase>",
        ),
    );
    let mut limits = SuitesLimits::default();
    limits.xml.max_token_bytes = 64;
    let report = scratch.run_with(&limits).expect("runs");
    let case = only_case(&report);
    assert_eq!(case.status, Status::Errored, "{case:?}");
    assert_eq!(actual(&report), [xbrl_xml::rules::LIMIT_TOKEN_SIZE]);
}

#[test]
fn instance_document_size_limit_is_enforced_by_the_runner() {
    let scratch = Scratch::new("instance-size");
    scratch.write(
        "case.xml",
        &testcase("dts/pass-instance.xml", "dts/smoke.xsd", ""),
    );
    scratch.write("testcases.xml", &index(&["case.xml"]));
    let mut limits = SuitesLimits::default();
    // The index and testcase fit; the instance does not.
    limits.xml.max_document_bytes = 512;
    let report = scratch.run_with(&limits).expect("runs");
    let case = only_case(&report);
    assert_eq!(case.status, Status::Errored, "{case:?}");
    assert_eq!(actual(&report), [xbrl_xml::rules::LIMIT_DOCUMENT_SIZE]);

    // Too small for the index itself: the run fails closed before any variation.
    limits.xml.max_document_bytes = 16;
    let error = scratch.run_with(&limits).expect_err("index size limit");
    assert_eq!(error.rule().as_str(), xbrl_xml::rules::LIMIT_DOCUMENT_SIZE);
}

#[test]
fn missing_root_is_a_suite_error() {
    let error = run_suite(std::env::temp_dir().join("xbrl-conf-does-not-exist")).expect_err("root");
    assert_eq!(error.rule().as_str(), rules::SUITE_ROOT_NOT_ACCESSIBLE);
}

#[test]
fn missing_index_is_a_suite_error() {
    let scratch = Scratch::new("missing-index");
    let error = run_suite(scratch.suite()).expect_err("index");
    assert_eq!(error.rule().as_str(), rules::NOT_FOUND);
}

#[test]
fn index_outside_the_suite_is_refused() {
    let scratch = Scratch::new("index-escape-root");
    let error = run_suite_with_index(scratch.suite(), "../outside.xml", &SuitesLimits::default())
        .expect_err("index escape");
    assert_eq!(error.rule().as_str(), rules::PATH_ESCAPE);
}
