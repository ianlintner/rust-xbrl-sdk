//! Contract tests for the stable CLI JSON output.
//!
//! These assertions pin field names, ordering and value vocabulary: agents and
//! downstream tools parse this shape, so a change here is a breaking change.
//! Normative basis: RFC 8259 (JSON, 2017-12); rule/severity/span vocabulary is
//! `xbrl_core::diagnostic` (XBRL 2.1 REC 2003-12-31 + errata 2013-02-20).

use xbrl_cli::json::{
    ConformanceCase, ConformanceCounts, ConformanceSummary, DiagnosticView, Envelope, InputInfo,
    OutputView, ParseSummary, SCHEMA_ID, SpanView, Status, Summary,
};
use xbrl_cli::{ExitStatus, run};
use xbrl_core::diagnostic::{Diagnostic, RuleId, Severity, SourceSpan};

fn published_schema() -> serde_json::Value {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/cli-result.schema.json");
    let text = std::fs::read_to_string(&path).expect("published JSON schema exists");
    serde_json::from_str(&text).expect("schema is valid JSON")
}

/// Validates `value` against the subset of JSON Schema draft 2020-12 that
/// `docs/cli-result.schema.json` uses: `type`, `const`, `enum`, `required`,
/// `properties`, `additionalProperties: false`, `items`, `oneOf`, `minimum`
/// and local `$ref`s (`#/$defs/...`).
///
/// Returns every violation found, so a failure names the offending pointer.
fn validate(schema: &serde_json::Value, value: &serde_json::Value) -> Vec<String> {
    fn go(
        root: &serde_json::Value,
        node: &serde_json::Value,
        value: &serde_json::Value,
        path: &str,
        out: &mut Vec<String>,
    ) {
        if let Some(reference) = node.get("$ref").and_then(|r| r.as_str()) {
            let name = reference
                .strip_prefix("#/$defs/")
                .unwrap_or_else(|| panic!("only local #/$defs refs are supported: {reference}"));
            let target = &root["$defs"][name];
            return go(root, target, value, path, out);
        }
        if let Some(expected) = node.get("const") {
            if value != expected {
                out.push(format!("{path}: expected const {expected}, got {value}"));
            }
        }
        if let Some(allowed) = node.get("enum").and_then(|e| e.as_array()) {
            if !allowed.contains(value) {
                out.push(format!("{path}: {value} not in enum {allowed:?}"));
            }
        }
        if let Some(kind) = node.get("type") {
            let kinds: Vec<&str> = match kind {
                serde_json::Value::String(single) => vec![single.as_str()],
                serde_json::Value::Array(list) => list.iter().filter_map(|k| k.as_str()).collect(),
                _ => panic!("`type` must be a string or array"),
            };
            let matches = kinds.iter().any(|kind| match *kind {
                "object" => value.is_object(),
                "array" => value.is_array(),
                "string" => value.is_string(),
                "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
                "boolean" => value.is_boolean(),
                "null" => value.is_null(),
                other => panic!("unsupported JSON Schema type {other}"),
            });
            if !matches {
                out.push(format!("{path}: {value} is not of type {kinds:?}"));
                return;
            }
        }
        if let (Some(minimum), Some(number)) = (node.get("minimum"), value.as_i64()) {
            if number < minimum.as_i64().expect("integer minimum") {
                out.push(format!("{path}: {number} is below minimum {minimum}"));
            }
        }
        match value {
            serde_json::Value::Object(object) => {
                for field in node
                    .get("required")
                    .and_then(|r| r.as_array())
                    .into_iter()
                    .flatten()
                {
                    let field = field.as_str().expect("required entries are strings");
                    if !object.contains_key(field) {
                        out.push(format!("{path}: missing required `{field}`"));
                    }
                }
                let properties = node.get("properties").and_then(|p| p.as_object());
                let closed =
                    node.get("additionalProperties") == Some(&serde_json::Value::Bool(false));
                for (key, child) in object {
                    let child_path = format!("{path}/{key}");
                    match properties.and_then(|p| p.get(key)) {
                        Some(subschema) => go(root, subschema, child, &child_path, out),
                        None if closed => {
                            out.push(format!("{child_path}: not allowed by the schema"))
                        }
                        None => {}
                    }
                }
            }
            serde_json::Value::Array(items) => {
                if let Some(subschema) = node.get("items") {
                    for (index, item) in items.iter().enumerate() {
                        go(root, subschema, item, &format!("{path}/{index}"), out);
                    }
                }
            }
            _ => {}
        }
        if let Some(branches) = node.get("oneOf").and_then(|o| o.as_array()) {
            let matching = branches
                .iter()
                .filter(|branch| {
                    let mut scratch = Vec::new();
                    go(root, branch, value, path, &mut scratch);
                    scratch.is_empty()
                })
                .count();
            if matching != 1 {
                out.push(format!(
                    "{path}: matched {matching} oneOf branches, expected exactly 1"
                ));
            }
        }
    }
    let mut out = Vec::new();
    go(schema, schema, value, "", &mut out);
    out
}

fn smoke_suite() -> String {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/conformance-smoke")
        .to_string_lossy()
        .into_owned()
}

#[test]
fn conformance_json_output_validates_against_the_published_schema() {
    let suite = smoke_suite();
    let outcome = run(["--json", "conformance", "--suite", suite.as_str()]);
    // The authored smoke suite has two deliberately unusable inputs.
    assert_eq!(
        outcome.status(),
        ExitStatus::Findings,
        "{}",
        outcome.stderr()
    );
    assert_eq!(outcome.stderr(), "");
    let value: serde_json::Value =
        serde_json::from_str(outcome.stdout()).expect("one JSON envelope");
    let violations = validate(&published_schema(), &value);
    assert!(
        violations.is_empty(),
        "schema violations: {violations:#?}\n{value:#}"
    );
    assert_eq!(value["schema"], SCHEMA_ID);
    assert_eq!(value["summary"]["counts"]["total"], 6);
}

#[test]
fn conformance_input_error_envelope_validates_against_the_published_schema() {
    let missing = smoke_suite().replace("conformance-smoke", "no-such-suite");
    let outcome = run(["--json", "conformance", "--suite", missing.as_str()]);
    assert_eq!(outcome.status(), ExitStatus::Input);
    let value: serde_json::Value =
        serde_json::from_str(outcome.stdout()).expect("one JSON envelope");
    let violations = validate(&published_schema(), &value);
    assert!(
        violations.is_empty(),
        "schema violations: {violations:#?}\n{value:#}"
    );
    assert_eq!(value["summary"]["kind"], "conformance-suite");
}

#[test]
fn conformance_usage_error_envelope_validates_against_the_published_schema() {
    let outcome = run(["--json", "conformance", "--suite", "a", "b"]);
    assert_eq!(outcome.status(), ExitStatus::Usage);
    let value: serde_json::Value =
        serde_json::from_str(outcome.stdout()).expect("one JSON envelope");
    let violations = validate(&published_schema(), &value);
    assert!(
        violations.is_empty(),
        "schema violations: {violations:#?}\n{value:#}"
    );
    assert_eq!(value["command"], "conformance");
    assert_eq!(value["summary"]["kind"], "usage");
}

#[test]
fn published_schema_declares_the_conformance_summary_additively() {
    let schema = published_schema();
    // Additive only: the schema id and the envelope's field set are unchanged.
    assert_eq!(schema["$id"], SCHEMA_ID);
    let commands = schema["properties"]["command"]["enum"].as_array().unwrap();
    assert!(commands.contains(&serde_json::json!("conformance")));
    for command in ["parse", "validate", "render", "unknown"] {
        assert!(commands.contains(&serde_json::json!(command)));
    }
    let one_of = schema["properties"]["summary"]["oneOf"].as_array().unwrap();
    assert!(one_of.contains(&serde_json::json!({"$ref": "#/$defs/conformanceSummary"})));
    for definition in ["conformanceSummary", "conformanceCounts", "conformanceCase"] {
        assert!(schema["$defs"][definition].is_object(), "{definition}");
    }
    let case = &schema["$defs"]["conformanceCase"];
    assert_eq!(
        case["properties"]["status"]["enum"],
        serde_json::json!(["passed", "failed", "unsupported", "errored"])
    );
    let counts = &schema["$defs"]["conformanceCounts"];
    for field in [
        "passed",
        "failed",
        "unsupported",
        "errored",
        "total",
        "is_clean",
    ] {
        assert!(
            counts["required"]
                .as_array()
                .unwrap()
                .contains(&serde_json::json!(field)),
            "conformanceCounts must require {field}"
        );
    }
    assert!(
        schema["$defs"]["errorSummary"]["properties"]["kind"]["enum"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("conformance-suite"))
    );
}

#[test]
fn conformance_summary_serializes_with_stable_field_order() {
    let summary = Summary::Conformance(ConformanceSummary {
        suite: "suite".to_owned(),
        counts: ConformanceCounts {
            passed: 1,
            failed: 0,
            unsupported: 0,
            errored: 0,
            total: 1,
            is_clean: true,
        },
        cases: vec![ConformanceCase {
            id: "a.xml#case#0".to_owned(),
            testcase_uri: "a.xml".to_owned(),
            testcase: Some("a.xml".to_owned()),
            name: "case".to_owned(),
            instance: None,
            status: "passed".to_owned(),
            expected: Vec::new(),
            actual: Vec::new(),
        }],
    });
    let json = serde_json::to_string(&summary).unwrap();
    assert_eq!(
        json,
        "{\"suite\":\"suite\",\"counts\":{\"passed\":1,\"failed\":0,\"unsupported\":0,\
         \"errored\":0,\"total\":1,\"is_clean\":true},\"cases\":[{\"id\":\"a.xml#case#0\",\
         \"testcase_uri\":\"a.xml\",\"testcase\":\"a.xml\",\"name\":\"case\",\"instance\":null,\
         \"status\":\"passed\",\"expected\":[],\"actual\":[]}]}"
    );
}

fn diagnostic() -> Diagnostic {
    Diagnostic::new(
        RuleId::new("xbrl-validate:unresolved-reference").unwrap(),
        Severity::Error,
        "contextRef \"missing\" has no context definition",
        Some(SourceSpan::new(120, 141).unwrap()),
    )
}

#[test]
fn diagnostic_view_has_stable_fields_lowercase_severity_and_half_open_span() {
    let view = DiagnosticView::from(&diagnostic());
    let value = serde_json::to_value(&view).unwrap();
    assert_eq!(
        serde_json::to_string(&view).unwrap(),
        "{\"rule\":\"xbrl-validate:unresolved-reference\",\"severity\":\"error\",\"message\":\"contextRef \\\"missing\\\" has no context definition\",\"span\":{\"start\":120,\"end\":141}}"
    );
    assert_eq!(value["severity"], "error");
    assert_eq!(value["span"]["start"], 120);
    assert_eq!(value["span"]["end"], 141);
    assert_eq!(value.as_object().unwrap().len(), 4);
}

#[test]
fn document_wide_diagnostic_has_null_span() {
    let finding = Diagnostic::new(
        RuleId::new("xbrl-validate:unsupported").unwrap(),
        Severity::Warning,
        "no DTS supplied",
        None,
    );
    let json = serde_json::to_string(&DiagnosticView::from(&finding)).unwrap();
    assert!(json.contains("\"span\":null"), "{json}");
    assert!(json.contains("\"severity\":\"warning\""), "{json}");
}

#[test]
fn severity_vocabulary_is_the_documented_lowercase_set() {
    for (severity, expected) in [
        (Severity::Info, "info"),
        (Severity::Warning, "warning"),
        (Severity::Error, "error"),
    ] {
        let finding = Diagnostic::new(
            RuleId::new("xbrl-core:test").unwrap(),
            severity,
            "message",
            None,
        );
        let value = serde_json::to_value(DiagnosticView::from(&finding)).unwrap();
        assert_eq!(value["severity"], expected);
    }
}

#[test]
fn envelope_field_order_and_schema_id_are_stable() {
    let envelope = Envelope {
        schema: SCHEMA_ID.to_owned(),
        command: "parse".to_owned(),
        status: Status::Ok,
        exit_code: 0,
        input: InputInfo {
            path: "instance.xbrl".to_owned(),
        },
        summary: Summary::Parse(ParseSummary {
            schema_refs: 1,
            contexts: 2,
            units: 2,
            facts: 4,
        }),
        diagnostics: Vec::new(),
        diagnostics_truncated: false,
        error: None,
        output: None,
    };
    let json = serde_json::to_string(&envelope).unwrap();
    let expected = concat!(
        "{\"schema\":\"xbrl-sdk/cli-result/v1\",\"command\":\"parse\",\"status\":\"ok\",",
        "\"exit_code\":0,\"input\":{\"path\":\"instance.xbrl\"},",
        "\"summary\":{\"schema_refs\":1,\"contexts\":2,\"units\":2,\"facts\":4},",
        "\"diagnostics\":[],\"diagnostics_truncated\":false,\"error\":null,\"output\":null}"
    );
    assert_eq!(json, expected);
}

#[test]
fn render_output_is_wrapped_with_exact_format_and_text() {
    let envelope = Envelope {
        schema: SCHEMA_ID.to_owned(),
        command: "render".to_owned(),
        status: Status::Ok,
        exit_code: 0,
        input: InputInfo {
            path: "instance.xbrl".to_owned(),
        },
        summary: Summary::Render {
            reports: 1,
            dts_entry: "example.xsd".to_owned(),
        },
        diagnostics: Vec::new(),
        diagnostics_truncated: false,
        error: None,
        output: Some(OutputView {
            format: "html".to_owned(),
            text: "<p>&amp;</p>\n".to_owned(),
        }),
    };
    let value = serde_json::to_value(&envelope).unwrap();
    assert_eq!(value["status"], "ok");
    assert_eq!(value["output"]["format"], "html");
    assert_eq!(value["output"]["text"], "<p>&amp;</p>\n");
}

#[test]
fn published_schema_matches_the_emitted_schema_id() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/cli-result.schema.json");
    let text = std::fs::read_to_string(&path).expect("published JSON schema exists");
    let schema: serde_json::Value = serde_json::from_str(&text).expect("schema is valid JSON");
    assert_eq!(schema["$id"], "xbrl-sdk/cli-result/v1");
    assert_eq!(schema["properties"]["schema"]["const"], SCHEMA_ID);
    for field in [
        "schema",
        "command",
        "status",
        "exit_code",
        "input",
        "summary",
        "diagnostics",
        "diagnostics_truncated",
        "error",
        "output",
    ] {
        assert!(
            schema["required"]
                .as_array()
                .unwrap()
                .contains(&serde_json::Value::from(field)),
            "schema must require {field}"
        );
    }
}

#[test]
fn published_schema_defines_the_diagnostic_shape() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/cli-result.schema.json");
    let text = std::fs::read_to_string(&path).unwrap();
    let schema: serde_json::Value = serde_json::from_str(&text).unwrap();
    let diagnostic = &schema["$defs"]["diagnostic"];
    assert_eq!(diagnostic["type"], "object");
    for field in ["rule", "severity", "message", "span"] {
        assert!(
            diagnostic["required"]
                .as_array()
                .unwrap()
                .contains(&serde_json::Value::from(field)),
            "diagnostic must require {field}"
        );
    }
    assert_eq!(
        diagnostic["properties"]["severity"]["enum"],
        serde_json::json!(["info", "warning", "error"])
    );
    assert_eq!(
        diagnostic["properties"]["span"]["type"],
        serde_json::json!(["object", "null"])
    );
}

#[test]
fn span_view_round_trips_byte_offsets() {
    let span = SpanView { start: 7, end: 7 };
    assert_eq!(
        serde_json::to_string(&span).unwrap(),
        "{\"start\":7,\"end\":7}"
    );
}
