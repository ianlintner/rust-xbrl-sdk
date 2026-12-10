//! End-to-end smoke test for the installed `xbrl` binary.
//!
//! The library tests cover `xbrl_cli::run` in isolation; this test proves the
//! binary writes captured output to the right stream and exits with the
//! documented code, which is what a user or an agent harness actually sees.

use std::path::Path;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_xbrl");

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run(args: &[&str]) -> Run {
    let output = Command::new(BIN).args(args).output().expect("spawn xbrl");
    Run {
        code: output.status.code().expect("process exited normally"),
        stdout: String::from_utf8(output.stdout).expect("stdout is UTF-8"),
        stderr: String::from_utf8(output.stderr).expect("stderr is UTF-8"),
    }
}

fn fixture(relative: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(relative)
        .to_string_lossy()
        .into_owned()
}

#[test]
fn version_exits_zero_and_prints_the_program_version() {
    let result = run(&["--version"]);
    assert_eq!(result.code, 0);
    assert_eq!(
        result.stdout,
        format!("xbrl {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(result.stderr, "");
}

#[test]
fn help_exits_zero_and_lists_the_implemented_commands() {
    let result = run(&["--help"]);
    assert_eq!(result.code, 0);
    assert!(result.stdout.contains("Usage: xbrl <COMMAND>"));
    for command in ["parse", "validate", "render", "conformance"] {
        assert!(
            result.stdout.contains(command),
            "help must mention {command}"
        );
    }
    assert_eq!(result.stderr, "");
}

#[test]
fn parse_of_a_real_fixture_exits_zero() {
    let result = run(&["parse", &fixture("instance/basic.xml")]);
    assert_eq!(result.code, 0);
    assert!(result.stdout.contains("schemaRefs: 1"), "{}", result.stdout);
    assert_eq!(result.stderr, "");
}

#[test]
fn parse_of_a_bad_root_exits_one_and_reports_its_rule() {
    let result = run(&["parse", &fixture("instance/invalid-root.xml")]);
    assert_eq!(result.code, 1);
    assert_eq!(result.stdout, "");
    assert!(
        result.stderr.contains("xbrl-instance:invalid-root"),
        "{}",
        result.stderr
    );
}

#[test]
fn validate_without_a_dts_exits_one_not_zero() {
    let result = run(&["validate", &fixture("instance/basic.xml")]);
    assert_eq!(result.code, 1);
    // Calculation and Dimensions both require a DTS and each report one
    // unsupported finding; the report is never clean without a DTS.
    assert!(result.stdout.contains("2 finding(s)"), "{}", result.stdout);
    assert!(
        result.stderr.contains("xbrl-validate:unsupported"),
        "{}",
        result.stderr
    );
}

#[test]
fn render_with_a_local_dts_exits_zero() {
    let result = run(&[
        "render",
        &fixture("instance/basic.xml"),
        "--dts",
        &fixture("taxonomy"),
        "--entry",
        "example.xsd",
    ]);
    assert_eq!(result.code, 0);
    assert!(result.stdout.contains("Assets"), "{}", result.stdout);
    assert_eq!(result.stderr, "");
}

#[test]
fn no_arguments_exits_two_with_usage() {
    let result = run(&[]);
    assert_eq!(result.code, 2);
    assert_eq!(result.stdout, "");
    assert!(result.stderr.contains("Usage: xbrl <COMMAND>"));
}

#[test]
fn json_output_is_a_single_line_envelope() {
    let result = run(&["--json", "parse", &fixture("instance/basic.xml")]);
    assert_eq!(result.code, 0);
    assert_eq!(result.stderr, "");
    assert!(
        result
            .stdout
            .starts_with("{\"schema\":\"xbrl-sdk/cli-result/v1\"")
    );
    assert!(result.stdout.ends_with("}\n"));
    assert_eq!(result.stdout.lines().count(), 1);
}

#[test]
fn conformance_over_the_smoke_suite_exits_one_because_two_cases_errored() {
    let result = run(&["conformance", "--suite", &fixture("conformance-smoke")]);
    // The authored smoke suite deliberately contains two unusable inputs, so a
    // clean exit is impossible for it: exit 1 proves errored drives the code.
    assert_eq!(result.code, 1, "stderr: {}", result.stderr);
    assert!(
        result
            .stdout
            .contains("passed 2, failed 1, unsupported 1, errored 2"),
        "{}",
        result.stdout
    );
    assert_eq!(
        result.stdout.lines().count(),
        9,
        "counts + column header + 6 cases + rule"
    );
    assert!(result.stderr.contains("xbrl-conformance:errored"));
    assert!(result.stderr.contains("xbrl-xml:malformed"));
}

#[test]
fn conformance_json_is_a_single_line_envelope_with_the_smoke_counts() {
    let result = run(&[
        "--json",
        "conformance",
        "--suite",
        &fixture("conformance-smoke"),
    ]);
    assert_eq!(result.code, 1);
    assert_eq!(result.stderr, "");
    assert_eq!(result.stdout.lines().count(), 1);
    let value: serde_json::Value = serde_json::from_str(&result.stdout).expect("JSON envelope");
    assert_eq!(value["command"], "conformance");
    assert_eq!(value["exit_code"], 1);
    assert_eq!(value["summary"]["counts"]["total"], 6);
    assert_eq!(value["summary"]["counts"]["passed"], 2);
    assert_eq!(value["summary"]["counts"]["failed"], 1);
    assert_eq!(value["summary"]["counts"]["unsupported"], 1);
    assert_eq!(value["summary"]["counts"]["errored"], 2);
}

#[test]
fn conformance_of_a_missing_suite_is_an_input_error_not_a_clean_run() {
    let missing = fixture("conformance-smoke").replace("conformance-smoke", "no-such-suite");
    let result = run(&["conformance", "--suite", &missing]);
    assert_eq!(result.code, 4);
    assert_eq!(result.stdout, "");
    assert!(
        result
            .stderr
            .contains("xbrl-conformance:suite-root-not-accessible"),
        "{}",
        result.stderr
    );
    // Exactly one `error` word: the diagnostic already names its severity.
    assert!(
        result.stderr.starts_with("error [xbrl-conformance:"),
        "{}",
        result.stderr
    );
}

#[test]
fn conformance_without_a_suite_exits_two() {
    let result = run(&["--json", "conformance"]);
    assert_eq!(result.code, 2);
    let value: serde_json::Value = serde_json::from_str(&result.stdout).expect("JSON envelope");
    assert_eq!(value["status"], "error");
    assert_eq!(value["summary"]["kind"], "usage");
    assert_eq!(value["exit_code"], 2);
}

#[test]
fn dimensional_fixtures_report_their_rule_through_the_cli() {
    let dts = fixture("taxonomy");
    let valid = run(&[
        "validate",
        &fixture("instance/dimensional-valid.xml"),
        "--dts",
        &dts,
        "--entry",
        "example-dimensions.xsd",
    ]);
    assert_eq!(valid.code, 0, "{}", valid.stderr);
    assert!(valid.stdout.contains("0 finding(s)"), "{}", valid.stdout);
    assert!(
        valid.stdout.contains("dimensions"),
        "the dimensions family must be reported as executed: {}",
        valid.stdout
    );
    for (fixture_name, rule) in [
        ("dimensional-invalid-member", "dimension-member-invalid"),
        (
            "dimensional-invalid-typed",
            "dimension-typed-member-invalid",
        ),
        ("dimensional-invalid-default", "dimension-default-stated"),
        (
            "dimensional-invalid-hypercube",
            "dimension-hypercube-invalid",
        ),
        ("dimensional-invalid-undeclared", "dimension-undeclared"),
    ] {
        let result = run(&[
            "validate",
            &fixture(&format!("instance/{fixture_name}.xml")),
            "--dts",
            &dts,
            "--entry",
            "example-dimensions.xsd",
        ]);
        assert_eq!(result.code, 1, "{fixture_name}");
        assert!(
            result.stderr.contains(&format!("xbrl-validate:{rule}")),
            "{fixture_name}: {}",
            result.stderr
        );
    }
}
