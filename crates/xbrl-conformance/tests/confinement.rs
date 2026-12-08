//! Negative tests: path confinement, suite limits and unusable roots.
//!
//! Every scratch suite lives under the run's `TMPDIR`; it is removed at the end
//! of the test that created it.

use std::fs;
use std::path::{Path, PathBuf};

use xbrl_conformance::{SuitesLimits, rules, run_suite, run_suite_with_index};

struct Scratch {
    root: PathBuf,
}

impl Scratch {
    /// Creates `<tmp>/<name>/suite` and `<tmp>/<name>/outside.xml`; the suite
    /// root is canonicalized afterwards.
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
        fs::write(self.root.join(rel), content).expect("write fixture");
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
    format!(
        "<?xml version=\"1.0\"?>\n<testcase xmlns=\"http://xbrl.org/2006/conformance\" name=\"neg-case\">\n  <data>\n    <schema>{schema}</schema>\n    <instance>{instance}</instance>\n  </data>\n  <result>{result}</result>\n</testcase>\n"
    )
}

#[test]
fn index_reference_escaping_the_suite_is_errored() {
    let scratch = Scratch::new("index-escape");
    scratch.write("testcases.xml", &index(&["../outside.xml"]));
    let report = run_suite(scratch.suite()).expect("runs");
    assert_eq!(report.total(), 1);
    assert_eq!(report.errored(), 1);
    assert_eq!(report.cases[0].actual, [rules::PATH_ESCAPE]);
    assert!(!report.is_clean());
}

#[test]
fn index_reference_with_remote_scheme_is_errored() {
    let scratch = Scratch::new("index-remote");
    scratch.write(
        "testcases.xml",
        &index(&["https://www.xbrl.org/suite/case.xml"]),
    );
    let report = run_suite(scratch.suite()).expect("runs");
    assert_eq!(report.cases[0].actual, [rules::REMOTE_URI]);
}

#[test]
fn instance_reference_escaping_the_suite_is_errored() {
    let scratch = Scratch::new("instance-escape");
    scratch.write(
        "case.xml",
        &testcase("../../../outside.xml", "dts/smoke.xsd", ""),
    );
    scratch.write("testcases.xml", &index(&["case.xml"]));
    let report = run_suite(scratch.suite()).expect("runs");
    assert_eq!(report.total(), 1);
    assert_eq!(report.errored(), 1);
    assert_eq!(report.cases[0].actual, [rules::PATH_ESCAPE]);
}

#[test]
fn schema_reference_escaping_the_suite_is_errored() {
    let scratch = Scratch::new("schema-escape");
    scratch.write(
        "case.xml",
        &testcase("dts/pass-instance.xml", "../../outside.xsd", ""),
    );
    scratch.write("testcases.xml", &index(&["case.xml"]));
    let report = run_suite(scratch.suite()).expect("runs");
    assert_eq!(report.errored(), 1);
    assert_eq!(report.cases[0].actual, [rules::PATH_ESCAPE]);
}

#[test]
fn missing_input_file_is_errored() {
    let scratch = Scratch::new("missing");
    scratch.write(
        "case.xml",
        &testcase("dts/no-such-instance.xml", "dts/smoke.xsd", ""),
    );
    scratch.write("testcases.xml", &index(&["case.xml"]));
    let report = run_suite(scratch.suite()).expect("runs");
    assert_eq!(report.errored(), 1);
    assert_eq!(report.cases[0].actual, [rules::NOT_FOUND]);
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
    let error = run_suite_with_index(scratch.suite(), "testcases.xml", &limits)
        .expect_err("entry budget must fail closed");
    assert_eq!(error.rule().as_str(), rules::LIMIT_EXCEEDED);
}

#[test]
fn testcase_budget_is_a_suite_error() {
    let scratch = Scratch::new("testcase-budget");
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
    let error = run_suite_with_index(scratch.suite(), "testcases.xml", &limits)
        .expect_err("testcase budget must fail closed");
    assert_eq!(error.rule().as_str(), rules::LIMIT_EXCEEDED);
}

#[test]
fn xml_reader_limits_are_enforced() {
    let scratch = Scratch::new("xml-budget");
    scratch.write("testcases.xml", &index(&["case.xml"]));
    scratch.write(
        "case.xml",
        &format!(
            "<?xml version=\"1.0\"?>\n<testcase xmlns=\"http://xbrl.org/2006/conformance\" name=\"deep\">{}</testcase>",
            "<data>".repeat(64)
        ),
    );
    let mut limits = SuitesLimits::default();
    limits.xml.max_depth = 3;
    let file = fs::File::open(scratch.suite().join("testcases.xml")).expect("index");
    let entries = xbrl_conformance::suite::parse_index(file, &limits).expect("index parses");
    assert_eq!(entries.len(), 1);
    let file = fs::File::open(scratch.suite().join("dts/pass-instance.xml")).expect("instance");
    let error = xbrl_xml::instance::parse_instance(file, limits.xml.clone())
        .expect_err("depth limit must fail closed");
    assert_eq!(error.rule().as_str(), xbrl_xml::rules::LIMIT_DEPTH);
}

#[test]
fn document_size_limit_is_enforced() {
    let scratch = Scratch::new("size-budget");
    let mut limits = SuitesLimits::default();
    limits.xml.max_document_bytes = 16;
    let file = fs::File::open(scratch.suite().join("dts/pass-instance.xml")).expect("instance");
    let error = xbrl_xml::instance::parse_instance(file, limits.xml.clone())
        .expect_err("size limit must fail closed");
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
