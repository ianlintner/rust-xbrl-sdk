//! Typed testcase vocabulary and its parser over the bounded [`xbrl_xml`] reader.
//!
//! Two document shapes are read, both in the XBRL conformance-suite style
//! (`http://xbrl.org/2006/conformance`):
//!
//! ```text
//! <testcases name="...">                      (index)
//!   <testcase uri="case1.xml"/>
//! </testcases>
//!
//! <testcase name="..." description="...">     (testcase)
//!   <data>                                    one input run
//!     <schema ...>taxonomy.xsd</schema>
//!     <instance ...>instance.xml</instance>
//!     <var .../>  <arg .../>...</arg>         ignored: no expression is evaluated
//!   </data>
//!   <result>
//!     <error>code</error>...   or   <table><tr><td>..</td></tr></table>
//!   </result>
//! </testcase>
//! ```
//!
//! Only the `instance` and `schema` references of a single `<data>` run are
//! interpreted. Anything else outside the reference vocabulary — a second
//! `<data>`, the index-level `<testcasesRelaxed>` flavour, arc or annotation
//! elements, an unexpected attribute — fails closed with
//! [`rules::UNSUPPORTED_STRUCTURE`]; a broken shape fails with
//! [`rules::INVALID_STRUCTURE`]. Reference text is trimmed and is subject to
//! the reader's token budget.
//!
//! Provenance of the authored smoke suite: `fixtures/conformance-smoke/README.md`.

use std::io::Read;

use xbrl_core::diagnostic::{Diagnostic, RuleId, Severity, SourceSpan};
use xbrl_xml::reader::{StartElement, XmlEvent, XmlReader};

use crate::SuitesLimits;
use crate::rules;

/// Namespace of the conformance-suite element vocabulary read by this module.
pub const CONFORMANCE_NAMESPACE: &str = "http://xbrl.org/2006/conformance";

/// One index entry: a reference to a testcase document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexEntry {
    /// The `uri` attribute with surrounding whitespace removed.
    pub uri: String,
}

/// One testcase document, after parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Testcase {
    /// The `name` attribute, trimmed; empty when absent.
    pub name: String,
    /// The `description` attribute, trimmed, when present and non-empty.
    pub description: Option<String>,
    /// The single `<data>` run this runner interprets.
    pub run: Run,
    /// The expected outcome from `<result>`.
    pub expected: ExpectedResult,
}

/// The input files of one variation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Run {
    /// `<instance>` references in document order (trimmed text content).
    pub instances: Vec<String>,
    /// `<schema>` references in document order (trimmed text content).
    pub schemas: Vec<String>,
}

/// What the suite says a variation must produce.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExpectedResult {
    /// `<result/>` with no child elements: the instance must raise no checked
    /// error.
    Valid,
    /// `<result><error>code</error>...</result>`: these codes are expected.
    /// An empty `<error/>` is a broken shape, not an expectation, and is
    /// rejected by [`parse_testcase`] with [`crate::rules::EMPTY_EXPECTATION`].
    Errors {
        /// The codes, in document order.
        codes: Vec<String>,
    },
    /// A `<table>` result with at least one row. Only the row count and any
    /// sibling `<error>` codes are recorded: comparing cell values with SDK
    /// findings is not implemented, so such cases are reported as
    /// unsupported, never passing. A `<table>` with no `<tr>` is a broken
    /// shape and is rejected by [`parse_testcase`].
    Table {
        /// Number of `<tr>` rows declared.
        rows: usize,
        /// Codes declared by `<error>` siblings of the `<table>`.
        codes: Vec<String>,
    },
}

impl ExpectedResult {
    /// The expected codes, or an empty vector for [`ExpectedResult::Valid`].
    #[must_use]
    pub fn codes(&self) -> Vec<String> {
        match self {
            Self::Errors { codes } | Self::Table { codes, .. } => codes.clone(),
            Self::Valid => Vec::new(),
        }
    }
}

fn diagnostic(rule: &str, message: impl Into<String>, span: Option<SourceSpan>) -> Diagnostic {
    Diagnostic::new(
        RuleId::new(rule).expect("static rule id"),
        Severity::Error,
        message,
        span,
    )
}

fn unsupported(local: &str, depth: usize, span: SourceSpan) -> Diagnostic {
    diagnostic(
        rules::UNSUPPORTED_STRUCTURE,
        format!("element <{local}> at depth {depth} is outside the supported suite vocabulary"),
        Some(span),
    )
}

fn invalid(message: impl Into<String>, span: Option<SourceSpan>) -> Diagnostic {
    diagnostic(
        rules::INVALID_STRUCTURE,
        message,
        Some(span.unwrap_or_else(empty_span)),
    )
}

fn empty_expectation(span: SourceSpan, what: &str) -> Diagnostic {
    diagnostic(
        rules::EMPTY_EXPECTATION,
        format!(
            "<result> declares {what}; that is neither an expected error code nor a comparison table"
        ),
        Some(span),
    )
}

fn empty_span() -> SourceSpan {
    SourceSpan::new(0, 0).expect("empty span")
}

fn is_conformance(start: &StartElement, local: &str) -> bool {
    start.name.local_name() == local
        && matches!(start.name.namespace(), Some(CONFORMANCE_NAMESPACE) | None)
}

fn attribute(start: &StartElement, local: &str) -> Option<String> {
    start
        .attributes
        .iter()
        .find(|a| a.name.namespace().is_none() && a.name.local_name() == local)
        .map(|a| a.value.clone())
}

/// True when every attribute is an unprefixed one listed in `allowed`.
fn attributes_allowed(start: &StartElement, allowed: &[&str]) -> bool {
    start
        .attributes
        .iter()
        .all(|a| a.name.namespace().is_none() && allowed.contains(&a.name.local_name()))
}

const INDEX_ATTRIBUTES: &[&str] = &["name", "targetNamespace", "schemaLocation", "id"];
/// Maximum `<error>` codes accepted from one testcase document.
const MAX_ERROR_CODES: usize = 4096;
const TESTCASE_ATTRIBUTES: &[&str] = &[
    "name",
    "description",
    "targetNamespace",
    "schemaLocation",
    "id",
];
const REFERENCE_ATTRIBUTES: &[&str] = &[
    "id",
    "readMeFirst",
    "arcrole",
    "role",
    "title",
    "show",
    "actuate",
    "type",
];

/// Parses a suite index and returns the distinct testcase references in
/// document order.
///
/// # Errors
///
/// Typed diagnostics for reader limits, malformed XML, refused constructs, a
/// missing root element and an entry count above
/// [`SuitesLimits::max_index_entries`].
pub fn parse_index<R: Read>(
    source: R,
    limits: &SuitesLimits,
) -> Result<Vec<IndexEntry>, Diagnostic> {
    let mut reader = XmlReader::new(source, limits.xml.clone());
    let mut entries: Vec<IndexEntry> = Vec::new();
    let mut depth = 0usize;
    let mut seen_root = false;
    while let Some(event) = reader.next_event()? {
        match event {
            XmlEvent::Start(start) => {
                depth += 1;
                match depth {
                    1 => {
                        if !is_conformance(&start, "testcases")
                            || !attributes_allowed(&start, INDEX_ATTRIBUTES)
                        {
                            return Err(unsupported(start.name.local_name(), depth, start.span));
                        }
                        seen_root = true;
                    }
                    2 => {
                        if !is_conformance(&start, "testcase") {
                            return Err(unsupported(start.name.local_name(), depth, start.span));
                        }
                        let uri = attribute(&start, "uri")
                            .map(|u| u.trim().to_owned())
                            .filter(|u| !u.is_empty())
                            .ok_or_else(|| {
                                invalid(
                                    "index <testcase> needs a non-empty uri attribute",
                                    Some(start.span),
                                )
                            })?;
                        if entries.len() >= limits.max_index_entries {
                            return Err(diagnostic(
                                rules::LIMIT_EXCEEDED,
                                format!(
                                    "index has more than {} testcase entries",
                                    limits.max_index_entries
                                ),
                                Some(start.span),
                            ));
                        }
                        if !entries.iter().any(|entry| entry.uri == uri) {
                            entries.push(IndexEntry { uri });
                        }
                    }
                    _ => return Err(unsupported(start.name.local_name(), depth, start.span)),
                }
            }
            XmlEvent::End(_) => depth = depth.saturating_sub(1),
            XmlEvent::Text(text) => {
                if depth > 0 && !text.text.trim().is_empty() {
                    return Err(invalid(
                        "unexpected character data in suite index",
                        Some(text.span),
                    ));
                }
            }
        }
    }
    if !seen_root {
        return Err(invalid("suite index has no root element", None));
    }
    Ok(entries)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReferenceKind {
    Instance,
    Schema,
}

#[derive(Debug, PartialEq, Eq)]
enum Open {
    Root,
    Data,
    Result,
    Error,
    Table,
    TableRow,
    TableCell,
    Reference(ReferenceKind),
    Ignored,
}

/// Mutable state for one testcase document.
#[derive(Debug, Default)]
struct TestcaseBuilder {
    // The root `name` attribute, recorded as soon as the root is read so an
    // errored testcase can still be identified in a report.
    name: String,
    /// The root `description` attribute, recorded with `name`.
    description: Option<String>,
    run: Option<Run>,
    result_seen: bool,
    table_rows: usize,
    codes: Vec<String>,
    reference: Option<(ReferenceKind, String, usize)>,
    /// Span of the `<result>` start element and whether it had any child.
    result_span: Option<SourceSpan>,
    /// Start span of every `<error>` whose code text was empty (or absent), and
    /// of every `<table>`, in document order.
    empty_errors: Vec<SourceSpan>,
    table_spans: Vec<(SourceSpan, usize)>,
    /// True when the `<result>` element had at least one child element.
    result_had_children: bool,
    /// Start span and accumulated text of the `<error>` currently open.
    error_span: Option<SourceSpan>,
    error_text: String,
}

/// Parses one testcase document.
///
/// # Errors
///
/// Typed diagnostics for reader limits, malformed XML, refused constructs and
/// a broken shape (no `<data>`, no `<result>`, more than one run, empty
/// reference text, an empty `<error>`, a `<table>` with no row).
pub fn parse_testcase<R: Read>(
    source: R,
    limits: &SuitesLimits,
) -> Result<Testcase, Box<TestcaseError>> {
    let mut builder = TestcaseBuilder::default();
    let parsed = parse_testcase_into(source, limits, &mut builder);
    let description = builder.description.clone();
    parsed.map_err(|diagnostic| {
        Box::new(TestcaseError {
            name: std::mem::take(&mut builder.name),
            description,
            diagnostic,
        })
    })
}

/// Parses one testcase document, recording the root `name` and `description`
/// in `builder` as soon as they are read, so a caller sees them even when the
/// rest of the document is rejected.
fn parse_testcase_into<R: Read>(
    source: R,
    limits: &SuitesLimits,
    builder: &mut TestcaseBuilder,
) -> Result<Testcase, Diagnostic> {
    let mut reader = XmlReader::new(source, limits.xml.clone());
    let mut stack: Vec<Open> = Vec::new();
    let mut description: Option<String> = None;
    while let Some(event) = reader.next_event()? {
        match event {
            XmlEvent::Start(start) => {
                let depth = stack.len() + 1;
                let open = match stack.last() {
                    None => {
                        if !is_conformance(&start, "testcase")
                            || !attributes_allowed(&start, TESTCASE_ATTRIBUTES)
                        {
                            return Err(unsupported(start.name.local_name(), depth, start.span));
                        }
                        builder.name = attribute(&start, "name")
                            .unwrap_or_default()
                            .trim()
                            .to_owned();
                        description = attribute(&start, "description")
                            .map(|d| d.trim().to_owned())
                            .filter(|d| !d.is_empty());
                        builder.description = description.clone();
                        Open::Root
                    }
                    Some(Open::Root) => match start.name.local_name() {
                        "data" if is_conformance(&start, "data") => {
                            if !attributes_allowed(&start, &["id"]) {
                                return Err(unsupported(
                                    start.name.local_name(),
                                    depth,
                                    start.span,
                                ));
                            }
                            if builder.run.is_some() {
                                return Err(diagnostic(
                                    rules::UNSUPPORTED_STRUCTURE,
                                    "a testcase with more than one <data> run is not supported",
                                    Some(start.span),
                                ));
                            }
                            builder.run = Some(Run::default());
                            Open::Data
                        }
                        "result" if is_conformance(&start, "result") => {
                            if !attributes_allowed(&start, &["id"]) {
                                return Err(unsupported(
                                    start.name.local_name(),
                                    depth,
                                    start.span,
                                ));
                            }
                            if builder.result_seen {
                                return Err(invalid(
                                    "testcase has more than one <result>",
                                    Some(start.span),
                                ));
                            }
                            builder.result_seen = true;
                            builder.result_span = Some(start.span);
                            Open::Result
                        }
                        _ => return Err(unsupported(start.name.local_name(), depth, start.span)),
                    },
                    Some(Open::Data) => match start.name.local_name() {
                        "instance" | "schema"
                            if is_conformance(&start, start.name.local_name()) =>
                        {
                            if !attributes_allowed(&start, REFERENCE_ATTRIBUTES) {
                                return Err(unsupported(
                                    start.name.local_name(),
                                    depth,
                                    start.span,
                                ));
                            }
                            let kind = if start.name.local_name() == "instance" {
                                ReferenceKind::Instance
                            } else {
                                ReferenceKind::Schema
                            };
                            builder.reference = Some((kind, String::new(), start.span.start()));
                            Open::Reference(kind)
                        }
                        "var" | "arg" | "readMeFirst"
                            if is_conformance(&start, start.name.local_name()) =>
                        {
                            Open::Ignored
                        }
                        _ => return Err(unsupported(start.name.local_name(), depth, start.span)),
                    },
                    Some(Open::Result) => match start.name.local_name() {
                        "error" if is_conformance(&start, "error") => {
                            builder.result_had_children = true;
                            builder.error_span = Some(start.span);
                            builder.error_text.clear();
                            Open::Error
                        }
                        "table" if is_conformance(&start, "table") => {
                            builder.result_had_children = true;
                            builder.table_spans.push((start.span, 0));
                            Open::Table
                        }
                        _ => return Err(unsupported(start.name.local_name(), depth, start.span)),
                    },
                    Some(Open::Table) => match start.name.local_name() {
                        "tr" if is_conformance(&start, "tr") => {
                            builder.table_rows += 1;
                            if let Some(last) = builder.table_spans.last_mut() {
                                last.1 += 1;
                            }
                            Open::TableRow
                        }
                        "error" if is_conformance(&start, "error") => {
                            builder.error_span = Some(start.span);
                            builder.error_text.clear();
                            Open::Error
                        }
                        _ => return Err(unsupported(start.name.local_name(), depth, start.span)),
                    },
                    Some(Open::TableRow | Open::TableCell) => match start.name.local_name() {
                        "td" | "th" if is_conformance(&start, start.name.local_name()) => {
                            Open::TableCell
                        }
                        _ => return Err(unsupported(start.name.local_name(), depth, start.span)),
                    },
                    Some(Open::Error | Open::Reference(_) | Open::Ignored) => {
                        return Err(unsupported(start.name.local_name(), depth, start.span));
                    }
                };
                stack.push(open);
            }
            XmlEvent::End(end) => {
                let Some(open) = stack.pop() else {
                    return Err(invalid("unbalanced end tag", Some(end.span)));
                };
                if open == Open::Error {
                    let text = builder.error_text.trim().to_owned();
                    builder.error_text.clear();
                    if text.is_empty() {
                        if let Some(span) = builder.error_span.take() {
                            builder.empty_errors.push(span);
                        }
                    } else {
                        if builder.codes.len() >= MAX_ERROR_CODES {
                            return Err(diagnostic(
                                rules::LIMIT_EXCEEDED,
                                format!(
                                    "more than {MAX_ERROR_CODES} <error> codes in one testcase"
                                ),
                                Some(end.span),
                            ));
                        }
                        builder.codes.push(text);
                    }
                    builder.error_span = None;
                }
                if let Open::Reference(_) = open {
                    let Some((kind, text, start)) = builder.reference.take() else {
                        return Err(invalid("reference state lost", Some(end.span)));
                    };
                    let text = text.trim().to_owned();
                    if text.is_empty() {
                        return Err(invalid(
                            "empty instance/schema reference in testcase",
                            Some(SourceSpan::new(start, start).expect("empty span")),
                        ));
                    }
                    let run = builder.run.get_or_insert_with(Run::default);
                    match kind {
                        ReferenceKind::Instance => run.instances.push(text),
                        ReferenceKind::Schema => run.schemas.push(text),
                    }
                }
            }
            XmlEvent::Text(text) => match stack.last() {
                Some(Open::Error) => builder.error_text.push_str(&text.text),
                Some(Open::Reference(_)) => {
                    if let Some((_, buffer, _)) = &mut builder.reference {
                        buffer.push_str(&text.text);
                    }
                }
                Some(Open::Ignored | Open::TableCell) => {}
                _ => {
                    if !text.text.trim().is_empty() {
                        return Err(invalid(
                            "unexpected character data in testcase",
                            Some(text.span),
                        ));
                    }
                }
            },
        }
    }
    if !stack.is_empty() {
        return Err(invalid("testcase ended with unclosed elements", None));
    }
    let Some(run) = builder.run.take() else {
        return Err(invalid("testcase has no <data> element", None));
    };
    if run.instances.is_empty() {
        return Err(invalid("testcase <data> has no <instance> reference", None));
    }
    if !builder.result_seen {
        return Err(invalid("testcase has no <result> element", None));
    }
    // A `<result>` is either empty (meaning "no error expected") or it declares
    // codes and/or one or more comparison tables. Anything else -- an empty
    // `<error/>`, a `<table>` with no row, `<result><error/></result>` -- is a
    // broken expectation. Treating it as `Valid` would let a case that expects
    // an error be reported as passing.
    if let Some((span, _)) = builder
        .table_spans
        .iter()
        .copied()
        .find(|(_, rows)| *rows == 0)
    {
        return Err(empty_expectation(span, "a <table> with no <tr> row"));
    }
    if let Some(span) = builder.empty_errors.first().copied() {
        return Err(empty_expectation(span, "an empty <error> code"));
    }
    // An empty `<result/>` means "no error expected". Any other `<result>` that
    // ends up with neither a code nor a row declares nothing decidable.
    if builder.codes.is_empty() && builder.table_rows == 0 && builder.result_span.is_some() {
        let span = builder.result_span.unwrap_or_else(empty_span);
        if !result_was_empty(builder) {
            return Err(empty_expectation(
                span,
                "a <result> with neither an <error> code nor a <table> row",
            ));
        }
    }
    let expected = if builder.table_rows > 0 {
        ExpectedResult::Table {
            rows: builder.table_rows,
            codes: std::mem::take(&mut builder.codes),
        }
    } else if builder.codes.is_empty() {
        ExpectedResult::Valid
    } else {
        ExpectedResult::Errors {
            codes: std::mem::take(&mut builder.codes),
        }
    };
    Ok(Testcase {
        name: builder.name.clone(),
        description,
        run,
        expected,
    })
}

/// Why a testcase document could not be parsed.
///
/// The root `name` and `description` attributes are captured even when the rest
/// of the document is rejected, so a caller can still identify the case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestcaseError {
    /// The root `name` attribute; empty when it was never read.
    pub name: String,
    /// The root `description` attribute, when present and non-empty.
    pub description: Option<String>,
    /// What was wrong with the document.
    pub diagnostic: Diagnostic,
}

impl std::fmt::Display for TestcaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "testcase {:?}: {}", self.name, self.diagnostic.message())
    }
}

impl std::error::Error for TestcaseError {}

/// An empty `<result>` means "no error expected". Any table span with no row has
/// already been rejected above, so a result is only undecidable here when it had
/// child elements but produced neither a code nor a row (for example a
/// `<table>` whose rows were all rejected).
fn result_was_empty(builder: &TestcaseBuilder) -> bool {
    !builder.result_had_children
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits() -> SuitesLimits {
        SuitesLimits::default()
    }

    #[test]
    fn index_entries_are_distinct_and_trimmed() {
        let index = br#"<?xml version="1.0"?>
<testcases xmlns="http://xbrl.org/2006/conformance" name="smoke">
  <testcase uri=" case-01-pass.xml "/>
  <testcase uri="case-02-fail.xml"/>
  <testcase uri="case-01-pass.xml"/>
</testcases>"#;
        let entries = parse_index(&index[..], &limits()).expect("index");
        let uris: Vec<_> = entries.iter().map(|e| e.uri.as_str()).collect();
        assert_eq!(uris, ["case-01-pass.xml", "case-02-fail.xml"]);
    }

    #[test]
    fn index_without_uri_is_an_invalid_structure() {
        let index =
            br#"<testcases xmlns="http://xbrl.org/2006/conformance"><testcase/></testcases>"#;
        let error = parse_index(&index[..], &limits()).expect_err("missing uri");
        assert_eq!(error.rule().as_str(), rules::INVALID_STRUCTURE);
    }

    #[test]
    fn relaxed_index_flavour_is_refused() {
        let index = br#"<testcasesRelaxed xmlns="http://xbrl.org/2006/conformance"/>"#;
        let error = parse_index(&index[..], &limits()).expect_err("relaxed");
        assert_eq!(error.rule().as_str(), rules::UNSUPPORTED_STRUCTURE);
    }

    #[test]
    fn testcase_valid_and_error_results_parse() {
        let valid = br#"<testcase xmlns="http://xbrl.org/2006/conformance" name="ok">
  <data><schema>tax.xsd</schema><instance>a.xml</instance></data>
  <result/>
</testcase>"#;
        let parsed = parse_testcase(&valid[..], &limits()).expect("valid");
        assert_eq!(parsed.name, "ok");
        assert_eq!(parsed.run.schemas, ["tax.xsd"]);
        assert_eq!(parsed.run.instances, ["a.xml"]);
        assert_eq!(parsed.expected, ExpectedResult::Valid);

        let errors = br#"<testcase xmlns="http://xbrl.org/2006/conformance">
  <data><instance>a.xml</instance></data>
  <result><error>xbrl:code</error><error>xbrl:other</error></result>
</testcase>"#;
        let parsed = parse_testcase(&errors[..], &limits()).expect("errors");
        assert_eq!(parsed.expected.codes(), ["xbrl:code", "xbrl:other"]);
    }

    #[test]
    fn table_result_records_rows() {
        let table = br#"<testcase xmlns="http://xbrl.org/2006/conformance">
  <data><instance>a.xml</instance></data>
  <result><table><tr><td>c</td><td>A</td></tr><tr><td>d</td><td>7</td></tr></table></result>
</testcase>"#;
        let parsed = parse_testcase(&table[..], &limits()).expect("table");
        assert!(matches!(
            parsed.expected,
            ExpectedResult::Table { rows: 2, .. }
        ));
    }

    #[test]
    fn empty_error_is_never_an_expectation_of_validity() {
        // `<result><error/></result>` used to parse as `Valid`, which would let a
        // clean instance be reported as passing a case that expects an error.
        for body in [
            "<result><error/></result>",
            "<result><error> </error></result>",
            "<result><error></error></result>",
        ] {
            let doc = format!(
                "<testcase xmlns=\"http://xbrl.org/2006/conformance\"><data><instance>a.xml</instance></data>{body}</testcase>"
            );
            let error = parse_testcase(doc.as_bytes(), &limits()).expect_err(body);
            assert_eq!(
                error.diagnostic.rule().as_str(),
                rules::EMPTY_EXPECTATION,
                "{body}"
            );
        }
    }

    #[test]
    fn empty_table_is_never_an_expectation_of_validity() {
        for body in [
            "<result><table/></result>",
            "<result><table></table></result>",
        ] {
            let doc = format!(
                "<testcase xmlns=\"http://xbrl.org/2006/conformance\"><data><instance>a.xml</instance></data>{body}</testcase>"
            );
            let error = parse_testcase(doc.as_bytes(), &limits()).expect_err(body);
            assert_eq!(
                error.diagnostic.rule().as_str(),
                rules::EMPTY_EXPECTATION,
                "{body}"
            );
        }
    }

    #[test]
    fn table_with_a_row_and_an_empty_error_is_rejected() {
        let doc = br#"<testcase xmlns="http://xbrl.org/2006/conformance">
  <data><instance>a.xml</instance></data>
  <result><table><tr><td>c</td></tr><error/></table></result>
</testcase>"#;
        let error = parse_testcase(&doc[..], &limits()).expect_err("empty error");
        assert_eq!(error.diagnostic.rule().as_str(), rules::EMPTY_EXPECTATION);
    }

    #[test]
    fn empty_result_with_a_comment_is_still_valid() {
        let doc = br#"<testcase xmlns="http://xbrl.org/2006/conformance">
      <data><instance>a.xml</instance></data>
      <result><!-- nothing expected --></result>
    </testcase>"#;
        let parsed = parse_testcase(&doc[..], &limits()).expect("comment only");
        assert_eq!(parsed.expected, ExpectedResult::Valid);
    }

    #[test]
    fn error_codes_are_trimmed_and_need_no_child_elements() {
        let doc = br#"<testcase xmlns="http://xbrl.org/2006/conformance">
  <data><instance>a.xml</instance></data>
  <result><error>  xbrl:idUnresolved  </error></result>
</testcase>"#;
        let parsed = parse_testcase(&doc[..], &limits()).expect("error");
        assert_eq!(parsed.expected.codes(), ["xbrl:idUnresolved"]);
    }

    #[test]
    fn a_rejected_testcase_still_reports_its_name() {
        let doc =
            br#"<testcase xmlns="http://xbrl.org/2006/conformance" name="named" description="why">
  <data><instance>a.xml</instance></data>
  <result><error/></result>
</testcase>"#;
        let error = parse_testcase(&doc[..], &limits()).expect_err("empty error");
        assert_eq!(error.name, "named");
        assert_eq!(error.description.as_deref(), Some("why"));
        assert_eq!(error.diagnostic.rule().as_str(), rules::EMPTY_EXPECTATION);
        assert!(error.to_string().contains("named"));
    }
}
