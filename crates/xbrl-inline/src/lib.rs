//! Inline XBRL (iXBRL) support: extracting the instance facts embedded in an
//! XHTML document.
//!
//! Status: **first slice** (XB-NEXT ticket 6). This crate reads XHTML as XML
//! with the same bounded reader and limits as `xbrl-xml`; it never executes
//! scripts, never fetches remote resources, and rejects entity expansion and
//! DOCTYPE declarations. Every finding is an
//! [`xbrl_core::diagnostic::Diagnostic`] with a stable `xbrl-inline:*` rule id.
//!
//! The supported subset is deliberately small: `ix:nonNumeric` (with
//! `ix:continuation`), `ix:nonFraction` (`format`, `scale`, `sign` within the
//! documented subset), `ix:resources` contexts/units and `ix:references`
//! schemaRefs. `ix:tuple`, `ix:footnote` and other inline constructs report
//! [`UNSUPPORTED`] instead of being silently skipped.
//!
//! Specification provenance: Inline XBRL 1.0 REC 2010-04-20 with corrected
//! errata 2011-08-17, §§2–5 (the `ix` namespace URI stays the same in 1.1).
//! Dependency boundary: `xbrl-core` and `xbrl-xml` only.

pub mod rules;

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};

use xbrl_core::diagnostic::{Diagnostic, RuleId, Severity, SourceSpan};
use xbrl_core::instance::Instance;
use xbrl_xml::instance::parse_instance;
use xbrl_xml::limits::Limits;
use xbrl_xml::reader::{NamespaceBinding, StartElement, XmlEvent, XmlReader};

use crate::rules::{
    CONTINUATION_BROKEN, CONTINUATION_CYCLE, DOCTYPE_FORBIDDEN, INVALID_ROOT, LIMIT_DEPTH,
    LIMIT_DOCUMENT_SIZE, LIMIT_ELEMENTS, REMOTE_REFERENCE, SCRIPT_FORBIDDEN, UNSUPPORTED,
};

/// The Inline XBRL namespace (both 1.0 and 1.1 use this URI).
pub const IX: &str = "http://www.xbrl.org/2013/inlineXBRL";
/// The XHTML namespace.
pub const XHTML: &str = "http://www.w3.org/1999/xhtml";
const XBRL_INSTANCE: &str = "http://www.xbrl.org/2003/instance";
const XBRL_LINKBASE: &str = "http://www.xbrl.org/2003/linkbase";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const XML_NAMESPACE: &str = "http://www.w3.org/XML/1998/namespace";

/// Options for [`extract_inline`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractOptions {
    /// The same resource limits the XML layer applies. They are enforced by
    /// the shared reader and by the inline element budget.
    pub limits: Limits,
}

impl Default for ExtractOptions {
    fn default() -> Self {
        Self {
            limits: Limits::default(),
        }
    }
}

fn error(rule: &str, message: impl Into<String>, span: SourceSpan) -> Diagnostic {
    Diagnostic::new(
        RuleId::new(rule).expect("static rule id"),
        Severity::Error,
        message,
        Some(span),
    )
}

fn empty_span() -> SourceSpan {
    SourceSpan::new(0, 0).expect("empty span")
}

fn is_ix(start: &StartElement, local: &str) -> bool {
    start.name.namespace() == Some(IX) && start.name.local_name() == local
}

fn attr<'a>(start: &'a StartElement, local: &str) -> Option<&'a str> {
    start
        .attributes
        .iter()
        .find(|a| a.name.namespace().is_none() && a.name.local_name() == local)
        .map(|a| a.value.as_str())
}

fn collapse(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn xml_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Re-labels shared reader findings with this crate's stable rule ids.
/// The reader is the authority on *what* happened; the inline layer owns the
/// `xbrl-inline:*` namespace consumers filter on.
fn map_reader_error(finding: Diagnostic) -> Diagnostic {
    let mapped = match finding.rule().as_str() {
        xbrl_xml::rules::DOCTYPE_FORBIDDEN => DOCTYPE_FORBIDDEN,
        xbrl_xml::rules::LIMIT_DOCUMENT_SIZE => LIMIT_DOCUMENT_SIZE,
        xbrl_xml::rules::LIMIT_DEPTH => LIMIT_DEPTH,
        _ => return finding,
    };
    Diagnostic::new(
        RuleId::new(mapped).expect("static rule id"),
        finding.severity(),
        finding.message().to_owned(),
        finding.span(),
    )
}

/// Copies an exact byte range from the original document.
fn slice(bytes: &[u8], span: SourceSpan) -> String {
    let start = span.start().min(bytes.len());
    let end = span.end().min(bytes.len()).max(start);
    String::from_utf8_lossy(&bytes[start..end]).into_owned()
}

/// Security checks applied to every non-root element before anything is
/// extracted. No network access and no script execution is ever possible.
fn security_check(start: &StartElement) -> Result<(), Diagnostic> {
    let local = start.name.local_name();
    if start.name.namespace() == Some(XHTML) && local == "script" {
        return Err(error(
            SCRIPT_FORBIDDEN,
            "script elements are not executed or extracted",
            start.span,
        ));
    }
    for attribute in &start.attributes {
        let name = attribute.name.local_name();
        if !matches!(
            name,
            "href" | "src" | "schemaLocation" | "action" | "formaction"
        ) {
            continue;
        }
        let value = collapse(&attribute.value);
        // A URI is remote when it has a non-`file` scheme or is
        // protocol-relative. Relative and `file:` references stay local.
        let remote = match value.split_once("://") {
            Some((scheme, _)) => !scheme.eq_ignore_ascii_case("file"),
            None => value.starts_with("//"),
        };
        if remote {
            return Err(error(
                REMOTE_REFERENCE,
                format!("remote reference in @{name} is not loaded"),
                start.span,
            ));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Capture {
    References,
    Resources,
    NonNumeric,
    NonFraction,
    Continuation,
}

impl Capture {
    fn is_resource(self) -> bool {
        matches!(self, Self::References | Self::Resources)
    }

    fn is_fact(self) -> bool {
        matches!(
            self,
            Self::NonNumeric | Self::NonFraction | Self::Continuation
        )
    }
}

#[derive(Debug)]
struct Active {
    kind: Capture,
    depth: usize,
    start: StartElement,
    text: String,
    /// Byte offset just after the wrapper's start tag.
    child_start: Option<usize>,
}

#[derive(Debug)]
struct FactDraft {
    start: StartElement,
    text: String,
    continued_at: Option<String>,
}

#[derive(Debug)]
struct ContinuationDraft {
    id: String,
    continued_at: Option<String>,
    text: String,
}

/// Extracts an [`Instance`] from an XHTML/iXBRL document.
///
/// The document must be well-formed XML in the XHTML namespace. All resource
/// limits from [`Limits`] apply. Extraction is fail-closed: any script element,
/// remote reference, unsupported inline construct or broken continuation chain
/// is an error and no partial instance is returned.
///
/// Contexts, units and schemaRefs are copied verbatim from the hidden section;
/// facts are serialized as `xbrli` items. The assembled XBRL 2.1 instance is
/// then typed by `xbrl_xml::instance::parse_instance` under the same limits, so
/// the typed model has one implementation.
///
/// # Errors
///
/// Returns a typed [`Diagnostic`] describing the first security, limit,
/// well-formedness or unsupported construct found. DTS semantics and taxonomy
/// validity are out of scope.
pub fn extract_inline<R: Read>(source: R, options: ExtractOptions) -> Result<Instance, Diagnostic> {
    let limits = options.limits;
    // Bound the source before materializing it. The shared reader enforces the
    // same limit, but the synthesized instance needs the original bytes.
    let mut bytes = Vec::new();
    source
        .take(limits.max_document_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| {
            error(
                rules::IO_ERROR,
                "failed to read the inline document",
                empty_span(),
            )
        })?;
    if bytes.len() as u64 > limits.max_document_bytes {
        return Err(error(
            LIMIT_DOCUMENT_SIZE,
            format!(
                "document exceeds the limit of {} bytes",
                limits.max_document_bytes
            ),
            SourceSpan::new(0, bytes.len()).expect("valid span"),
        ));
    }

    let mut reader = XmlReader::new(Cursor::new(bytes.clone()), limits.clone());
    let mut elements = 0u32;
    let mut depth = 0usize;
    let mut root_ns: Vec<NamespaceBinding> = Vec::new();
    let mut hidden_depth: Option<usize> = None;
    let mut active: Option<Active> = None;
    let mut hidden_xml: Vec<String> = Vec::new();
    let mut fact_drafts: Vec<FactDraft> = Vec::new();
    let mut continuations: Vec<ContinuationDraft> = Vec::new();

    while let Some(event) = reader.next_event().map_err(map_reader_error)? {
        match event {
            XmlEvent::Start(start) => {
                elements = elements.saturating_add(1);
                if elements > limits.max_instance_elements {
                    return Err(error(
                        LIMIT_ELEMENTS,
                        "inline element count exceeds limit",
                        start.span,
                    ));
                }
                depth += 1;
                if depth == 1 {
                    if start.name.namespace() != Some(XHTML) || start.name.local_name() != "html" {
                        return Err(error(
                            INVALID_ROOT,
                            "expected xhtml:html as the document root",
                            start.span,
                        ));
                    }
                    root_ns = start.namespaces.clone();
                    continue;
                }
                security_check(&start)?;
                if is_ix(&start, "tuple") || is_ix(&start, "footnote") || is_ix(&start, "exclude") {
                    return Err(error(
                        UNSUPPORTED,
                        format!(
                            "ix:{} is not supported in this slice",
                            start.name.local_name()
                        ),
                        start.span,
                    ));
                }
                if let Some(open) = &mut active {
                    if depth > open.depth {
                        if open.kind.is_fact()
                            && (is_ix(&start, "nonNumeric")
                                || is_ix(&start, "nonFraction")
                                || is_ix(&start, "continuation"))
                        {
                            return Err(error(
                                UNSUPPORTED,
                                "nested inline facts are not supported",
                                start.span,
                            ));
                        }
                        if open.kind.is_resource() && open.child_start.is_none() {
                            open.child_start = Some(start.span.start());
                        }
                    }
                    continue;
                }
                if is_ix(&start, "hidden") {
                    hidden_depth = Some(depth);
                } else if is_ix(&start, "references") || is_ix(&start, "resources") {
                    if hidden_depth.is_none() {
                        return Err(error(
                            UNSUPPORTED,
                            "inline resources must be inside ix:hidden",
                            start.span,
                        ));
                    }
                    let kind = if is_ix(&start, "references") {
                        Capture::References
                    } else {
                        Capture::Resources
                    };
                    active = Some(Active {
                        kind,
                        depth,
                        child_start: Some(start.span.end()),
                        start,
                        text: String::new(),
                    });
                } else if is_ix(&start, "nonNumeric")
                    || is_ix(&start, "nonFraction")
                    || is_ix(&start, "continuation")
                {
                    let kind = if is_ix(&start, "nonNumeric") {
                        Capture::NonNumeric
                    } else if is_ix(&start, "nonFraction") {
                        Capture::NonFraction
                    } else {
                        Capture::Continuation
                    };
                    active = Some(Active {
                        kind,
                        depth,
                        start,
                        text: String::new(),
                        child_start: None,
                    });
                }
            }
            XmlEvent::Text(text) => {
                if let Some(open) = &mut active {
                    if open.kind.is_fact() {
                        open.text.push_str(&text.text);
                    }
                }
            }
            XmlEvent::End(end) => {
                if let Some(open) = active.take() {
                    if depth == open.depth {
                        match open.kind {
                            Capture::References | Capture::Resources => {
                                let from = open.child_start.unwrap_or(open.start.span.start());
                                let raw = slice(
                                    &bytes,
                                    SourceSpan::new(from, end.span.start()).expect("valid span"),
                                );
                                if !raw.trim().is_empty() {
                                    hidden_xml.push(raw);
                                }
                            }
                            Capture::NonNumeric | Capture::NonFraction => {
                                let continued_at = attr(&open.start, "continuedAt").map(collapse);
                                fact_drafts.push(FactDraft {
                                    start: open.start,
                                    text: open.text,
                                    continued_at,
                                });
                            }
                            Capture::Continuation => {
                                let id = attr(&open.start, "id").map(collapse).unwrap_or_default();
                                if id.is_empty() {
                                    return Err(error(
                                        CONTINUATION_BROKEN,
                                        "ix:continuation has no id",
                                        open.start.span,
                                    ));
                                }
                                continuations.push(ContinuationDraft {
                                    id,
                                    continued_at: attr(&open.start, "continuedAt").map(collapse),
                                    text: open.text,
                                });
                            }
                        }
                        let _ = end;
                    } else {
                        // Still inside the captured element: restore it so the
                        // outer End finalizes it.
                        active = Some(open);
                    }
                } else if hidden_depth == Some(depth) && is_ix_end(&end, "hidden") {
                    hidden_depth = None;
                }
                depth -= 1;
            }
        }
    }

    let continuations_by_id: HashMap<&str, &ContinuationDraft> = continuations
        .iter()
        .map(|continuation| (continuation.id.as_str(), continuation))
        .collect();
    let mut seen_ids = HashSet::new();
    for continuation in &continuations {
        if !seen_ids.insert(continuation.id.as_str()) {
            return Err(error(
                CONTINUATION_BROKEN,
                format!("duplicate ix:continuation id {}", continuation.id),
                continuation.span(),
            ));
        }
    }

    let mut synthesized = String::new();
    synthesized.push_str("<xbrli:xbrl");
    for binding in &root_ns {
        let prefix = binding
            .prefix()
            .map_or("xmlns".to_owned(), |p| format!("xmlns:{p}"));
        synthesized.push_str(&format!(" {}=\"{}\"", prefix, xml_escape(binding.uri())));
    }
    // Declarations for the namespaces used by the synthesized facts and the
    // copied hidden resources, unless the root already binds them.
    for (prefix, uri) in [
        ("xbrli", XBRL_INSTANCE),
        ("link", XBRL_LINKBASE),
        ("xlink", XLINK),
        ("xml", XML_NAMESPACE),
    ] {
        let already = root_ns
            .iter()
            .any(|b| b.prefix() == Some(prefix) || b.prefix().is_none() && b.uri() == uri);
        if !already {
            synthesized.push_str(&format!(" xmlns:{prefix}=\"{uri}\""));
        }
    }
    synthesized.push('>');
    for raw in &hidden_xml {
        synthesized.push_str(raw);
    }
    for draft in &fact_drafts {
        synthesized.push_str(&serialize_fact(draft, &continuations_by_id)?);
    }
    synthesized.push_str("</xbrli:xbrl>");

    parse_instance(Cursor::new(synthesized.into_bytes()), limits)
}

impl ContinuationDraft {
    fn span(&self) -> SourceSpan {
        empty_span()
    }
}

/// Resolves a continuation chain and appends its text to the fact's text.
fn continuation_text(
    first: &str,
    by_id: &HashMap<&str, &ContinuationDraft>,
    start_span: SourceSpan,
) -> Result<String, Diagnostic> {
    let mut out = String::new();
    let mut current = Some(first);
    let mut visited = HashSet::new();
    while let Some(id) = current {
        if !visited.insert(id) {
            return Err(error(
                CONTINUATION_CYCLE,
                format!("ix:continuation cycle through id {id}"),
                start_span,
            ));
        }
        let Some(next) = by_id.get(id) else {
            return Err(error(
                CONTINUATION_BROKEN,
                format!("missing ix:continuation target {id}"),
                start_span,
            ));
        };
        out.push(' ');
        out.push_str(&next.text);
        current = next.continued_at.as_deref();
    }
    Ok(out)
}

/// Converts one inline fact into a serialized `xbrli` item element.
fn serialize_fact(
    draft: &FactDraft,
    by_id: &HashMap<&str, &ContinuationDraft>,
) -> Result<String, Diagnostic> {
    let start = &draft.start;
    let name = attr(start, "name")
        .map(collapse)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| error(UNSUPPORTED, "inline fact has no @name", start.span))?;
    let context_ref = attr(start, "contextRef")
        .map(collapse)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| error(UNSUPPORTED, "inline fact has no @contextRef", start.span))?;

    let mut value = draft.text.clone();
    if draft.kind_is_fraction() {
        value = transform_numeric(value, start)?;
    } else if let Some(first) = &draft.continued_at {
        value.push_str(&continuation_text(first, by_id, start.span)?);
    }
    value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if value.is_empty() {
        value.push_str("  ");
    }

    let mut out = format!("<{name} contextRef=\"{}\"", xml_escape(&context_ref));
    if let Some(unit_ref) = attr(start, "unitRef") {
        out.push_str(&format!(" unitRef=\"{}\"", xml_escape(&collapse(unit_ref))));
    }
    if draft.kind_is_fraction() {
        if let Some(decimals) = attr(start, "decimals") {
            out.push_str(&format!(
                " decimals=\"{}\"",
                xml_escape(&collapse(decimals))
            ));
        }
        if let Some(precision) = attr(start, "precision") {
            out.push_str(&format!(
                " precision=\"{}\"",
                xml_escape(&collapse(precision))
            ));
        }
    }
    if let Some(id) = attr(start, "id") {
        out.push_str(&format!(" id=\"{}\"", xml_escape(&collapse(id))));
    }
    out.push('>');
    out.push_str(&xml_escape(&value));
    out.push_str(&format!("</{name}>"));
    Ok(out)
}

impl FactDraft {
    /// Whether the source element was `ix:nonFraction`.
    fn kind_is_fraction(&self) -> bool {
        self.start.name.local_name() == "nonFraction"
    }
}

/// Applies the documented numeric subset: `ixt:numcomma` (grouping separator
/// removal), the default no-op format, integer `scale` and `sign="-"`.
/// Any other format, a fraction format, or a non-integer scale reports
/// `xbrl-inline:unsupported`.
fn transform_numeric(text: String, start: &StartElement) -> Result<String, Diagnostic> {
    let format = attr(start, "format").map(collapse).unwrap_or_default();
    if !format.is_empty()
        && !matches!(
            format.as_str(),
            "ixt:no-determined-pattern" | "ixt:numcomma"
        )
    {
        return Err(error(
            UNSUPPORTED,
            format!("numeric format {format:?} is not supported in this slice"),
            start.span,
        ));
    }
    let scale = match attr(start, "scale").map(collapse) {
        None => 0,
        Some(value) if value.is_empty() => 0,
        Some(value) => value.parse::<i32>().map_err(|_| {
            error(
                UNSUPPORTED,
                format!("scale {value:?} is not a supported integer"),
                start.span,
            )
        })?,
    };
    let negative = match attr(start, "sign").map(collapse).as_deref() {
        None | Some("") | Some("+") => false,
        Some("-") => true,
        Some(other) => {
            return Err(error(
                UNSUPPORTED,
                format!("sign {other:?} is not supported"),
                start.span,
            ));
        }
    };
    let value = if format == "ixt:numcomma" {
        text.chars().filter(|ch| *ch != ',').collect::<String>()
    } else {
        text
    };
    let trimmed = value.trim();
    let (mut value, negative_from_parens) = if trimmed.starts_with('(') && trimmed.ends_with(')') {
        (trimmed[1..trimmed.len() - 1].to_owned(), true)
    } else {
        (trimmed.to_owned(), false)
    };
    let negative = negative || negative_from_parens;

    // Apply `scale`: the displayed digits are the fact value multiplied by
    // 10^scale, so the fact value shifts the decimal point left by `scale`.
    value = apply_scale(&value, scale);
    if negative && !value.starts_with('-') {
        value = format!("-{value}");
    }
    Ok(value.trim().to_owned())
}

/// Moves the decimal point `scale` places to the left (positive scale) or
/// right (negative scale) without rounding or floating-point arithmetic.
fn apply_scale(value: &str, scale: i32) -> String {
    if scale == 0 {
        return value.trim().to_owned();
    }
    let (sign, digits) = value
        .strip_prefix('-')
        .map_or((false, value.trim()), |rest| (true, rest));
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let mut combined = format!("{whole}{fraction}");
    let point = whole.len() as i32 - scale;
    let mut out = if point <= 0 {
        format!("0.{}{}", "0".repeat((-point) as usize), combined)
    } else if point as usize >= combined.len() {
        combined.push_str(&"0".repeat(point as usize - combined.len()));
        combined
    } else {
        combined.insert(point as usize, '.');
        combined
    };
    while out.contains('.') && out.ends_with('0') {
        out.pop();
    }
    if out.ends_with('.') {
        out.pop();
    }
    if sign && out != "0" {
        format!("-{out}")
    } else {
        out
    }
}

fn is_ix_end(end: &xbrl_xml::reader::EndElement, local: &str) -> bool {
    end.name.namespace() == Some(IX) && end.name.local_name() == local
}
