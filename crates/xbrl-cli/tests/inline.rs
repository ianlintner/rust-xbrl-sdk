//! Additive CLI tests for `--input-kind inline`.
//!
//! The default XML path, envelope fields and exit codes are unchanged; these
//! tests only assert the new routing and that inline security findings surface
//! as typed diagnostics in the same envelope.

use std::path::{Path, PathBuf};

use xbrl_cli::{ExitStatus, run};

fn fixture(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(relative)
}

fn json(args: &[&str]) -> serde_json::Value {
    let outcome = run(args);
    assert_eq!(outcome.stderr(), "", "args: {args:?}");
    let stdout = outcome.stdout();
    assert_eq!(stdout.lines().count(), 1, "one envelope line: {args:?}");
    let value: serde_json::Value = serde_json::from_str(stdout).expect("valid JSON envelope");
    assert_eq!(value["schema"], "xbrl-sdk/cli-result/v1");
    assert_eq!(value["exit_code"], outcome.status().code());
    value
}

#[test]
fn help_lists_the_input_kind_flag_for_all_three_commands() {
    for topic in ["parse", "validate", "render"] {
        let outcome = run([topic, "--help"]);
        assert_eq!(outcome.status(), ExitStatus::Success);
        assert!(
            outcome.stdout().contains("--input-kind"),
            "{} help: {}",
            topic,
            outcome.stdout()
        );
    }
}

#[test]
fn inline_is_a_valid_input_kind_and_xml_remains_the_default() {
    let file = fixture("inline/basic.xhtml").to_string_lossy().into_owned();
    let value = json(&["--json", "parse", &file, "--input-kind", "inline"]);
    assert_eq!(value["status"], "ok");
    assert_eq!(value["summary"]["schema_refs"], 1);
    assert_eq!(value["summary"]["contexts"], 2);
    assert_eq!(value["summary"]["units"], 1);
    assert_eq!(value["summary"]["facts"], 3);
    assert_eq!(value["diagnostics"], serde_json::json!([]));

    // Explicit `xml` and the omitted default behave identically.
    let xml = fixture("instance/basic.xml").to_string_lossy().into_owned();
    let explicit = json(&["--json", "parse", &xml, "--input-kind", "xml"]);
    let implicit = json(&["--json", "parse", &xml]);
    assert_eq!(explicit["summary"], implicit["summary"]);
}

#[test]
fn inline_validate_and_render_run_the_same_core_rules() {
    let file = fixture("inline/basic.xhtml").to_string_lossy().into_owned();
    let dts = fixture("taxonomy").to_string_lossy().into_owned();
    let validated = json(&[
        "--json",
        "validate",
        &file,
        "--input-kind",
        "inline",
        "--dts",
        &dts,
        "--entry",
        "example.xsd",
    ]);
    assert_eq!(validated["status"], "ok");
    assert_eq!(validated["summary"]["findings"], 0);
    assert_eq!(validated["summary"]["dts_entry"], "example.xsd");

    let rendered = json(&[
        "--json",
        "render",
        &file,
        "--input-kind",
        "inline",
        "--dts",
        &dts,
        "--entry",
        "example.xsd",
        "--format",
        "text",
    ]);
    assert_eq!(rendered["status"], "ok");
    assert!(
        rendered["output"]["text"]
            .as_str()
            .is_some_and(|text| text.contains("Revenue"))
    );
}

#[test]
fn hostile_inline_input_fails_closed_in_the_json_envelope() {
    let file = fixture("inline/script.xhtml")
        .to_string_lossy()
        .into_owned();
    let value = json(&["--json", "validate", &file, "--input-kind", "inline"]);
    assert_eq!(value["status"], "findings");
    assert_eq!(value["exit_code"], 1);
    assert_eq!(
        value["diagnostics"][0]["rule"],
        "xbrl-inline:script-forbidden"
    );
    assert_eq!(value["diagnostics"][0]["severity"], "error");
    assert_eq!(value["error"], serde_json::Value::Null);
}

#[test]
fn unknown_input_kind_and_conformance_are_usage_errors() {
    let file = fixture("inline/basic.xhtml").to_string_lossy().into_owned();
    let value = json(&["--json", "parse", &file, "--input-kind", "html5"]);
    assert_eq!(value["exit_code"], 2);
    assert_eq!(value["summary"]["kind"], "usage");
    assert!(
        value["error"]
            .as_str()
            .is_some_and(|message| message.contains("unsupported input kind"))
    );

    let suite = fixture("conformance-smoke").to_string_lossy().into_owned();
    let value = json(&[
        "--json",
        "conformance",
        "--suite",
        &suite,
        "--input-kind",
        "inline",
    ]);
    assert_eq!(value["exit_code"], 2);
    assert_eq!(value["summary"]["kind"], "usage");
}
