//! Command execution over the typed SDK crates.
//!
//! Each command runs locally: it reads an instance with `xbrl-xml`, optionally
//! discovers a DTS with `xbrl-taxonomy`, then calls `xbrl-validate` or
//! `xbrl-render`. `conformance` hands a local suite directory to
//! `xbrl-conformance`, which runs the same validator over each testcase
//! variation. No validation decision is made here and rendering never
//! re-parses XML. Failures are typed diagnostics (parse/DTS/validation) or
//! explicit input errors; neither is ever presented as a successful result.

use std::fmt::Write as _;

use xbrl_conformance::{SuiteReport, run_suite};
use xbrl_core::diagnostic::{Diagnostic, Severity};
use xbrl_core::instance::Instance;
use xbrl_inline::{ExtractOptions, extract_inline};
use xbrl_render::{
    RenderInput, RenderOptions, build_reports, render_csv, render_html, render_text,
};
use xbrl_taxonomy::dts::{Dts, DtsBuilder};
use xbrl_validate::{RuleSet, ValidationLimits, Validator};
use xbrl_xml::instance::parse_instance;
use xbrl_xml::limits::Limits;

use crate::ExitStatus;
use crate::args::{
    ConformanceArgs, DtsArgs, Format, InputKind, InstanceArgs, RenderArgs, ValidateArgs,
};
use crate::json::{
    ConformanceCase, ConformanceCounts, ConformanceSummary, OutputView, ParseSummary, Summary,
    ValidateSummary,
};

/// Everything one command needs in order to be rendered as human or JSON text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CommandResult {
    /// Stable subcommand name for the JSON envelope.
    pub command: &'static str,
    /// Instance path exactly as supplied by the caller.
    pub path: String,
    /// Process exit status.
    pub status: ExitStatus,
    /// Command-specific body.
    pub summary: Summary,
    /// Typed findings in deterministic order.
    pub diagnostics: Vec<Diagnostic>,
    /// Whether the producing component dropped findings.
    pub diagnostics_truncated: bool,
    /// Human-readable reason for [`ExitStatus::Input`].
    pub error: Option<String>,
    /// Whether [`Self::error`] already carries a rendered diagnostic
    /// (`<severity> [<rule>] <message>`) rather than a bare message.
    pub error_is_rendered: bool,
    /// Rendered payload for `render`.
    pub output: Option<OutputView>,
    /// Human-readable summary (empty when the command failed).
    pub human_stdout: String,
}

impl CommandResult {
    fn success(
        command: &'static str,
        path: String,
        summary: Summary,
        human_stdout: String,
        output: Option<OutputView>,
    ) -> Self {
        Self {
            command,
            path,
            status: ExitStatus::Success,
            summary,
            diagnostics: Vec::new(),
            diagnostics_truncated: false,
            error: None,
            error_is_rendered: false,
            output,
            human_stdout,
        }
    }

    fn findings(
        command: &'static str,
        path: String,
        summary: Summary,
        diagnostics: Vec<Diagnostic>,
        truncated: bool,
        human_stdout: String,
    ) -> Self {
        let status = if diagnostics
            .iter()
            .any(|finding| finding.severity() == Severity::Error)
        {
            ExitStatus::Findings
        } else {
            ExitStatus::Success
        };
        Self {
            command,
            path,
            status,
            summary,
            diagnostics,
            diagnostics_truncated: truncated,
            error: None,
            error_is_rendered: false,
            output: None,
            human_stdout,
        }
    }

    fn input_error(command: &'static str, path: String, error: String) -> Self {
        Self {
            command,
            path,
            status: ExitStatus::Input,
            summary: Summary::Error {
                kind: "input".to_owned(),
            },
            diagnostics: Vec::new(),
            diagnostics_truncated: false,
            error: Some(error),
            error_is_rendered: false,
            output: None,
            human_stdout: String::new(),
        }
    }

    fn discovery_error(
        command: &'static str,
        path: String,
        summary: Summary,
        finding: Diagnostic,
    ) -> Self {
        Self::findings(command, path, summary, vec![finding], false, String::new())
    }
}

fn read_instance(
    command: &'static str,
    path: &str,
    kind: InputKind,
) -> Result<Instance, Box<CommandResult>> {
    let file = std::fs::File::open(path).map_err(|error| {
        Box::new(CommandResult::input_error(
            command,
            path.to_owned(),
            format!("cannot read instance `{path}`: {error}"),
        ))
    })?;
    let parsed = match kind {
        InputKind::Xml => parse_instance(file, Limits::default()),
        InputKind::Inline => extract_inline(file, ExtractOptions::default()),
    };
    parsed.map_err(|finding| {
        Box::new(CommandResult::findings(
            command,
            path.to_owned(),
            Summary::Error {
                kind: "parse".to_owned(),
            },
            vec![finding],
            false,
            String::new(),
        ))
    })
}

fn discover(command: &'static str, path: &str, dts: &DtsArgs) -> Result<Dts, Box<CommandResult>> {
    let builder = DtsBuilder::new(&dts.root).map_err(|finding| {
        Box::new(CommandResult::discovery_error(
            command,
            path.to_owned(),
            empty_summary(command, Some(&dts.entry)),
            finding,
        ))
    })?;
    builder.discover(&dts.entry).map_err(|finding| {
        Box::new(CommandResult::discovery_error(
            command,
            path.to_owned(),
            empty_summary(command, Some(&dts.entry)),
            finding,
        ))
    })
}

fn empty_summary(command: &'static str, dts_entry: Option<&str>) -> Summary {
    match command {
        "validate" => Summary::Validate(ValidateSummary {
            rules_executed: Vec::new(),
            findings: 0,
            errors: 0,
            warnings: 0,
            info: 0,
            findings_truncated: false,
            dts_entry: dts_entry.map(ToOwned::to_owned),
        }),
        // Checked by the callers of `discover`.
        _ => Summary::Render {
            reports: 0,
            dts_entry: dts_entry.unwrap_or_default().to_owned(),
        },
    }
}

/// Runs `xbrl parse <INSTANCE>`.
pub(crate) fn parse(args: InstanceArgs) -> CommandResult {
    let path = args.path.clone();
    let instance = match read_instance("parse", &path, args.input_kind) {
        Ok(instance) => instance,
        Err(result) => return *result,
    };
    let summary = ParseSummary {
        schema_refs: instance.schema_refs.len(),
        contexts: instance.contexts.len(),
        units: instance.units.len(),
        facts: instance.facts.len(),
    };
    let human = format!(
        "parsed {path}\nschemaRefs: {}\ncontexts: {}\nunits: {}\nfacts: {}\n",
        summary.schema_refs, summary.contexts, summary.units, summary.facts
    );
    CommandResult::success("parse", path, Summary::Parse(summary), human, None)
}

/// Runs `xbrl validate <INSTANCE> [--dts DIR --entry REF]`.
pub(crate) fn validate(args: ValidateArgs) -> CommandResult {
    let path = args.path.clone();
    let instance = match read_instance("validate", &path, args.input_kind) {
        Ok(instance) => instance,
        Err(result) => return *result,
    };
    let dts = match args.dts.as_ref() {
        Some(dts) => match discover("validate", &path, dts) {
            Ok(dts) => Some(dts),
            Err(result) => return *result,
        },
        None => None,
    };
    let report = Validator::new(RuleSet::default(), ValidationLimits::default())
        .validate(&instance, dts.as_ref());
    let summary = ValidateSummary {
        rules_executed: report
            .executed()
            .iter()
            .map(|rule| (*rule).to_owned())
            .collect(),
        findings: report.findings().len(),
        errors: report.error_count(),
        warnings: report
            .findings()
            .iter()
            .filter(|finding| finding.severity() == Severity::Warning)
            .count(),
        info: report
            .findings()
            .iter()
            .filter(|finding| finding.severity() == Severity::Info)
            .count(),
        findings_truncated: report.findings_truncated(),
        dts_entry: args.dts.as_ref().map(|dts| dts.entry.clone()),
    };
    let human = format!(
        "validated {path}: {} finding(s) ({} error(s), {} warning(s), {} info), rules: {}\n",
        summary.findings,
        summary.errors,
        summary.warnings,
        summary.info,
        summary.rules_executed.join(", ")
    );
    CommandResult::findings(
        "validate",
        path,
        Summary::Validate(summary),
        report.findings().to_vec(),
        report.findings_truncated(),
        human,
    )
}

/// Runs `xbrl render <INSTANCE> --dts DIR --entry REF [--format FMT]`.
pub(crate) fn render(args: RenderArgs) -> CommandResult {
    let path = args.path.clone();
    let instance = match read_instance("render", &path, args.input_kind) {
        Ok(instance) => instance,
        Err(result) => return *result,
    };
    let dts = match discover("render", &path, &args.dts) {
        Ok(dts) => dts,
        Err(result) => return *result,
    };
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
    let text = match args.format {
        Format::Text => render_text(&reports),
        Format::Html => render_html(&reports),
        Format::Csv => reports
            .iter()
            .map(render_csv)
            .collect::<Vec<_>>()
            .join("\n"),
    };
    let summary = Summary::Render {
        reports: reports.len(),
        dts_entry: args.dts.entry.clone(),
    };
    CommandResult::success(
        "render",
        path,
        summary,
        text.clone(),
        Some(OutputView {
            format: args.format.as_str().to_owned(),
            text,
        }),
    )
}

/// Runs `xbrl conformance --suite <DIR>`.
///
/// Handlers and output shape are exercised by `crates/xbrl-cli/tests/commands.rs`,
/// `cli.rs` and `mvp_integration.rs`.
pub(crate) fn conformance(args: ConformanceArgs) -> CommandResult {
    let suite = args.suite.clone();
    let report = match run_suite(&suite) {
        Ok(report) => report,
        // The root, its index or a suite-wide budget is unusable: nothing was
        // executed, so this is an input failure, never a clean run.
        Err(finding) => {
            let message = finding.to_string();
            // `Diagnostic`'s Display is `<severity> [<rule>] <message>`, so the
            // text renderer must not prefix `error:` a second time.
            let mut result = CommandResult::findings(
                "conformance",
                suite,
                Summary::Error {
                    kind: "conformance-suite".to_owned(),
                },
                vec![finding],
                false,
                String::new(),
            )
            .with_input_error(message);
            result.error_is_rendered = true;
            return result;
        }
    };
    let summary = conformance_summary(&suite, &report);
    // Exit 0 only when nothing errored (mirrors `SuiteReport::is_clean`).
    let status = if report.is_clean() {
        ExitStatus::Success
    } else {
        ExitStatus::Findings
    };
    let human = design_table(&summary);
    let mut result = CommandResult::findings(
        "conformance",
        suite,
        Summary::Conformance(summary),
        errored_diagnostics(&report),
        false,
        human,
    );
    result.status = status;
    result
}

impl CommandResult {
    /// Re-labels a `findings` result as an [`ExitStatus::Input`] failure while
    /// keeping its typed diagnostic.
    fn with_input_error(mut self, message: String) -> Self {
        self.status = ExitStatus::Input;
        self.error = Some(message);
        self
    }
}

/// Builds the JSON body of a `conformance` run.
///
/// Handlers and output shape are exercised by `crates/xbrl-cli/tests/commands.rs`.
pub(crate) fn conformance_summary(suite: &str, report: &SuiteReport) -> ConformanceSummary {
    ConformanceSummary {
        suite: suite.to_owned(),
        counts: ConformanceCounts {
            passed: report.passed(),
            failed: report.failed(),
            unsupported: report.unsupported(),
            errored: report.errored(),
            total: report.total(),
            is_clean: report.is_clean(),
        },
        cases: report
            .cases
            .iter()
            .map(|case| ConformanceCase {
                id: case.id.clone(),
                testcase_uri: case.testcase_uri.clone(),
                testcase: case.testcase.clone(),
                name: case.name.clone(),
                instance: case.instance.clone(),
                status: case.status.as_str().to_owned(),
                expected: case.expected.clone(),
                actual: case.actual.clone(),
            })
            .collect(),
    }
}

/// The `Errored` cases as error-severity diagnostics on stderr in text mode.
///
/// One diagnostic per errored case so a human sees why a run is not clean
/// without parsing the table. The rule id is the runner's own
/// `xbrl-conformance:errored`; the message carries the underlying ids the
/// runner recorded (`xbrl-xml:malformed`,
/// `xbrl-conformance:empty-expectation`, ...) and the case id.
fn errored_diagnostics(report: &SuiteReport) -> Vec<Diagnostic> {
    report
        .cases
        .iter()
        .filter(|case| case.status == xbrl_conformance::Status::Errored)
        .map(|case| {
            let rules = if case.actual.is_empty() {
                "no rule id recorded".to_owned()
            } else {
                case.actual.join(", ")
            };
            let message = sanitize(&format!(
                "case `{}` ({}) errored ({rules})",
                case.name, case.id
            ));
            Diagnostic::new(
                xbrl_core::diagnostic::RuleId::new("xbrl-conformance:errored")
                    .expect("static rule id"),
                Severity::Error,
                message,
                None,
            )
        })
        .collect()
}

/// Fixed-width per-case table printed by text mode (after the counts line).
///
/// Columns are `status`, `case id`, `expected`, `actual`. Widths are bounded so
/// a hostile suite with a very long name cannot push the table off the screen.
/// Every cell is also sanitized (see [`sanitize`]) so control characters in a
/// suite's names cannot emit terminal escapes or forge extra table rows.
fn design_table(summary: &ConformanceSummary) -> String {
    const MAX_ID: usize = 60;
    const MAX_IDS: usize = 48;
    let rows: Vec<[String; 4]> = summary
        .cases
        .iter()
        .map(|case| {
            [
                sanitize(&case.status),
                sanitize_and_clip(&case.id, MAX_ID),
                sanitize_and_clip(&joined(&case.expected), MAX_IDS),
                sanitize_and_clip(&joined(&case.actual), MAX_IDS),
            ]
        })
        .collect();
    let headers = ["status", "case", "expected", "actual"];
    let mut widths = headers.map(str::len);
    for row in &rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let mut out = String::new();
    let counts = summary.counts;
    let _ = writeln!(
        out,
        "suite {}: {} case(s) — passed {}, failed {}, unsupported {}, errored {}, is_clean {}",
        sanitize_and_clip(&summary.suite, 80),
        counts.total,
        counts.passed,
        counts.failed,
        counts.unsupported,
        counts.errored,
        counts.is_clean
    );
    for (index, header) in headers.iter().enumerate() {
        let _ = write!(out, "{header:<width$}", width = widths[index]);
        if index + 1 < headers.len() {
            let _ = write!(out, "  ");
        }
    }
    out.push('\n');
    for (index, width) in widths.iter().enumerate() {
        let _ = write!(out, "{:-<width$}", "", width = width);
        if index + 1 < widths.len() {
            let _ = write!(out, "  ");
        }
    }
    out.push('\n');
    for row in &rows {
        for (index, cell) in row.iter().enumerate() {
            let _ = write!(out, "{cell:<width$}", width = widths[index]);
            if index + 1 < row.len() {
                let _ = write!(out, "  ");
            }
        }
        out.push('\n');
    }
    out
}

/// Joins sorted ids with `,`; empty when there are none.
fn joined(ids: &[String]) -> String {
    ids.join(",")
}

/// Replaces every control character except `\t` with `?` so text-mode output
/// stays one record per line and cannot carry terminal escape sequences.
fn sanitize(text: &str) -> String {
    text.chars()
        .map(|ch| {
            if ch.is_control() && ch != '\t' {
                '?'
            } else {
                ch
            }
        })
        .collect()
}

/// [`sanitize`], then truncate to `max` characters with [`clip`].
fn sanitize_and_clip(text: &str, max: usize) -> String {
    clip(&sanitize(text), max)
}

/// Truncates `text` to `max` characters (not bytes), marking the cut with `…`.
fn clip(text: &str, max: usize) -> String {
    let mut clipped: String = text.chars().take(max).collect();
    if clipped.len() < text.len() {
        clipped.push('…');
    }
    clipped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severity_drives_the_exit_status() {
        let finding = Diagnostic::new(
            xbrl_core::diagnostic::RuleId::new("xbrl-core:test").unwrap(),
            Severity::Warning,
            "warning only",
            None,
        );
        let result = CommandResult::findings(
            "validate",
            "x.xbrl".to_owned(),
            Summary::Error {
                kind: "usage".to_owned(),
            },
            vec![finding],
            false,
            String::new(),
        );
        assert_eq!(result.status, ExitStatus::Success);
        assert_eq!(result.diagnostics.len(), 1);
    }

    #[test]
    fn control_characters_are_replaced_in_the_text_table() {
        let summary = ConformanceSummary {
            suite: "suite\u{1b}]0;title\u{7}\nforged".to_owned(),
            counts: ConformanceCounts {
                passed: 0,
                failed: 0,
                unsupported: 0,
                errored: 0,
                total: 1,
                is_clean: true,
            },
            cases: vec![ConformanceCase {
                id: "a.xml#\u{1b}[2Jevil\nrow".to_owned(),
                testcase_uri: "a.xml".to_owned(),
                testcase: Some("a.xml".to_owned()),
                name: "evil\u{1b}[31m".to_owned(),
                instance: Some("i.xml".to_owned()),
                status: "passed".to_owned(),
                expected: vec![],
                actual: vec![],
            }],
        };
        let table = design_table(&summary);
        assert!(!table.contains('\u{1b}'), "{table:?}");
        assert!(!table.contains("\nforged"), "{table:?}");
        // One counts line, a header, a rule and exactly one case row.
        assert_eq!(table.lines().count(), 4, "{table:?}");
        assert!(table.contains("a.xml#?[2Jevil?row"), "{table:?}");
    }
}
