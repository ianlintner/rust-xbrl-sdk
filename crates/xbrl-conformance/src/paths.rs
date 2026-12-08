//! Path confinement for suite references.
//!
//! Every reference taken from suite XML is checked in two independent steps:
//!
//! 1. it must not name the network: a `file` scheme with a relative path (or no
//!    scheme at all) is accepted, every other scheme is rejected with
//!    [`rules::REMOTE_URI`];
//! 2. `..` segments are resolved lexically *before* any filesystem access and
//!    must stay under the suite root ([`rules::PATH_ESCAPE`]). Only then is the
//!    path canonicalized, and the canonical path must also stay under the
//!    canonical root, so a symlink cannot lead outside either.
//!
//! Failures return `Ok(None)` and push a diagnostic onto the supplied vector;
//! callers decide whether that is a variation outcome or a suite-level error.

use std::path::{Component, Path, PathBuf};

use xbrl_core::diagnostic::{Diagnostic, RuleId, Severity};

use crate::rules;

pub(crate) fn diagnostic(rule: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(
        RuleId::new(rule).expect("static rule id"),
        Severity::Error,
        message,
        None,
    )
}

/// Resolves `reference`, relative to the directory `base_rel` (both inside
/// `root`), to an absolute existing file inside `root`.
///
/// `root` must already be canonical.
pub(crate) fn resolve_local(
    root: &Path,
    base_rel: &str,
    reference: &str,
    problems: &mut Vec<Diagnostic>,
) -> Option<PathBuf> {
    let trimmed = reference.trim();
    if trimmed.is_empty() {
        problems.push(diagnostic(rules::INVALID_STRUCTURE, "empty file reference"));
        return None;
    }
    let path_part = match split_reference(trimmed) {
        Ok(path) => path,
        Err(diag) => {
            problems.push(diag);
            return None;
        }
    };
    let decoded = match percent_decode(&path_part) {
        Some(decoded) => decoded,
        None => {
            problems.push(diagnostic(
                rules::INVALID_STRUCTURE,
                format!("invalid percent-encoding in reference {reference:?}"),
            ));
            return None;
        }
    };

    let mut rel = PathBuf::new();
    for component in base_rel.split('/') {
        if !component.is_empty() && component != "." {
            rel.push(component);
        }
    }
    for component in Path::new(&decoded).components() {
        match component {
            Component::Normal(part) => rel.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                if !rel.pop() {
                    problems.push(diagnostic(
                        rules::PATH_ESCAPE,
                        format!("reference {reference:?} escapes the suite directory"),
                    ));
                    return None;
                }
            }
            Component::RootDir | Component::Prefix(_) => {
                problems.push(diagnostic(
                    rules::PATH_ESCAPE,
                    format!("absolute reference {reference:?} is outside the suite directory"),
                ));
                return None;
            }
        }
    }

    let candidate = root.join(&rel);
    let Ok(canonical) = std::fs::canonicalize(&candidate) else {
        problems.push(diagnostic(
            rules::NOT_FOUND,
            format!("reference {reference:?} does not resolve inside the suite"),
        ));
        return None;
    };
    if !canonical.starts_with(root) {
        problems.push(diagnostic(
            rules::PATH_ESCAPE,
            format!("reference {reference:?} resolves outside the suite directory"),
        ));
        return None;
    }
    if !canonical.is_file() {
        problems.push(diagnostic(
            rules::NOT_FOUND,
            format!("reference {reference:?} is not a file"),
        ));
        return None;
    }
    Some(canonical)
}

/// Splits a reference into its path part, refusing remote schemes and
/// stripping query and fragment for local ones.
fn split_reference(reference: &str) -> Result<String, Diagnostic> {
    let without_fragment = reference
        .split_once('#')
        .map_or(reference, |(head, _)| head);
    let mut path_part = without_fragment
        .split_once('?')
        .map_or(without_fragment, |(head, _)| head);
    if let Some((scheme, rest)) = without_fragment.split_once(':') {
        let looks_like_scheme = !scheme.is_empty()
            && !scheme.contains('/')
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        if looks_like_scheme {
            let relative = if scheme.eq_ignore_ascii_case("file") {
                rest.strip_prefix("//localhost/")
            } else {
                None
            };
            match relative {
                Some(relative) => {
                    path_part = relative.split_once('?').map_or(relative, |(head, _)| head)
                }
                None => {
                    return Err(diagnostic(
                        rules::REMOTE_URI,
                        format!(
                            "remote or absolute URI {reference:?} is not permitted; only suite-relative files"
                        ),
                    ));
                }
            }
        }
    }
    Ok(path_part.to_owned())
}

/// Percent-decodes `input`; `None` on a malformed escape or non-UTF-8 result.
fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = (bytes.get(i + 1).copied()? as char).to_digit(16)?;
            let lo = (bytes.get(i + 2).copied()? as char).to_digit(16)?;
            out.push(u8::try_from(hi * 16 + lo).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("xbrl-conf-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("suite/cases")).expect("scratch tree");
        fs::write(dir.join("suite/cases/a.xml"), "<a/>").expect("write");
        fs::write(dir.join("outside.xml"), "<a/>").expect("write");
        fs::canonicalize(dir.join("suite")).expect("canonical")
    }

    #[test]
    fn percent_decoding_rejects_malformed_escapes() {
        assert_eq!(percent_decode("a%20b").as_deref(), Some("a b"));
        assert_eq!(percent_decode("%zz"), None);
        assert_eq!(percent_decode("%4"), None);
    }

    #[test]
    fn relative_reference_inside_root_resolves() {
        let root = scratch("resolve");
        let mut problems = Vec::new();
        assert!(resolve_local(&root, "cases", "a.xml", &mut problems).is_some());
        assert!(problems.is_empty(), "{problems:?}");
        fs::remove_dir_all(root.parent().expect("parent")).expect("cleanup");
    }

    #[test]
    fn parent_traversal_is_rejected() {
        let root = scratch("escape");
        let mut problems = Vec::new();
        assert!(resolve_local(&root, "cases", "../../outside.xml", &mut problems).is_none());
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].rule().as_str(), rules::PATH_ESCAPE);
        fs::remove_dir_all(root.parent().expect("parent")).expect("cleanup");
    }

    #[test]
    fn remote_and_absolute_references_are_rejected() {
        let root = scratch("remote");
        let mut problems = Vec::new();
        assert!(resolve_local(&root, "", "https://example.com/a.xml", &mut problems).is_none());
        assert_eq!(problems[0].rule().as_str(), rules::REMOTE_URI);
        problems.clear();
        assert!(resolve_local(&root, "", "file:///etc/passwd", &mut problems).is_none());
        assert_eq!(problems[0].rule().as_str(), rules::REMOTE_URI);
        problems.clear();
        assert!(resolve_local(&root, "cases", "../../outside.xml#frag", &mut problems).is_none());
        assert_eq!(problems[0].rule().as_str(), rules::PATH_ESCAPE);
        fs::remove_dir_all(root.parent().expect("parent")).expect("cleanup");
    }

    #[test]
    fn missing_file_is_reported() {
        let root = scratch("missing");
        let mut problems = Vec::new();
        assert!(resolve_local(&root, "cases", "missing.xml", &mut problems).is_none());
        assert_eq!(problems[0].rule().as_str(), rules::NOT_FOUND);
        fs::remove_dir_all(root.parent().expect("parent")).expect("cleanup");
    }
}
