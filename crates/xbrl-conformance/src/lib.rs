//! Local, fail-closed runner for XBRL conformance-suite style testcases.
//!
//! [`run_suite`] reads an already-unpacked suite directory: an index document
//! listing testcase files, then each testcase's `<data>` instance and schema
//! references. Every variation is executed by [`xbrl_validate::Validator`] and
//! classified as [`Status::Passed`], [`Status::Failed`], [`Status::Unsupported`]
//! or [`Status::Errored`]. There is no CLI in this crate and no network I/O:
//! only files inside the suite directory are read.
//!
//! # What is and is not claimed
//!
//! This crate executes the subset of a suite that the SDK validator models. It
//! does **not** claim conformance to any standard, and it never vendors a
//! third-party corpus: the checked-in fixtures are an authored smoke suite
//! (`fixtures/conformance-smoke/`). Expected XBRL error codes that have no
//! `xbrl-validate:*` equivalent are reported as [`Status::Unsupported`] with
//! [`rules::UNSUPPORTED_ERROR_CODE`], never as passing.
//!
//! # Mapping rules
//!
//! * `expected = <result/>` (no errors): `Passed` when the validator report has
//!   no finding; `Unsupported` when it carries any `xbrl-validate:unsupported`
//!   or `xbrl-validate:limit-exceeded` finding (the run did not decide the
//!   document); `Failed` otherwise.
//! * `expected = <error>` codes: each expected code is mapped to an SDK rule id
//!   through [`code_map`]. Any code without a mapping makes the variation
//!   `Unsupported`. Otherwise `Passed` when every mapped rule id is present in
//!   the report, `Failed` when one is missing.
//! * `expected = <table>`: `Unsupported`; cell comparison is not implemented.
//! * A testcase that cannot be parsed, whose references escape the suite, whose
//!   files cannot be read, or whose instance or DTS cannot be loaded yields one
//!   `Errored` variation carrying the violating diagnostics.
//!
//! # Determinism
//!
//! Cases follow index entry order, then instance reference order. Expected codes
//! and actual rule ids are sorted and deduplicated, so two runs over the same
//! directory produce equal [`SuiteReport`] values.
//!
//! Dependency boundary: `xbrl-core`, `xbrl-xml`, `xbrl-taxonomy` and
//! `xbrl-validate` only (see `docs/architecture.md`). `xbrl-validate` is the
//! only crate that decides validity; this crate only reports its findings.

pub mod code_map;
pub mod paths;
pub mod rules;
pub mod suite;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use xbrl_core::diagnostic::Diagnostic;
use xbrl_core::instance::Instance;
use xbrl_taxonomy::dts::{Dts, DtsBuilder, DtsLimits};
use xbrl_validate::{RuleSet, ValidationLimits, ValidationReport, Validator};
use xbrl_xml::instance::parse_instance;
use xbrl_xml::limits::Limits;

use crate::paths::diagnostic;
use crate::suite::{ExpectedResult, Testcase};

/// File name of the suite index inside a suite directory.
pub const DEFAULT_INDEX: &str = "testcases.xml";

/// Resource budgets for one suite run. Exceeding a suite-wide budget fails the
/// run with [`rules::LIMIT_EXCEEDED`]; per-document limits come from
/// [`Limits`], [`DtsLimits`] and [`ValidationLimits`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuitesLimits {
    /// Maximum testcase entries accepted from the index. Default: 10_000.
    pub max_index_entries: usize,
    /// Maximum testcase documents processed. Default: 10_000.
    pub max_testcases: usize,
    /// Maximum variations (instances) executed. Default: 20_000.
    pub max_variations: usize,
    /// XML reader limits applied to every suite document, instance and schema.
    pub xml: Limits,
    /// Taxonomy discovery budgets applied to every schema of a run.
    pub dts: DtsLimits,
    /// Validation budgets applied to every run.
    pub validation: ValidationLimits,
    /// Which validator rule families run.
    pub rule_set: RuleSet,
}

impl Default for SuitesLimits {
    fn default() -> Self {
        Self {
            max_index_entries: 10_000,
            max_testcases: 10_000,
            max_variations: 20_000,
            xml: Limits::default(),
            dts: DtsLimits::default(),
            validation: ValidationLimits::default(),
            rule_set: RuleSet::default(),
        }
    }
}

/// Per-variation outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Status {
    /// The validator decided the variation and its outcome matched `<result>`.
    Passed,
    /// The validator decided the variation and its outcome contradicted `<result>`.
    Failed,
    /// The variation could not be decided: an expected code without an SDK
    /// equivalent, a table result, or an explicit `xbrl-validate:unsupported`
    /// finding. Never counted as passed.
    Unsupported,
    /// The suite itself is unusable for this variation: malformed testcase,
    /// escaping reference, unreadable or unparsable input file.
    Errored,
}

impl Status {
    /// Stable lowercase label used in reports.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Unsupported => "unsupported",
            Self::Errored => "errored",
        }
    }

    /// The four statuses in report order.
    #[must_use]
    pub fn all() -> [Status; 4] {
        [Self::Passed, Self::Failed, Self::Unsupported, Self::Errored]
    }
}

impl std::fmt::Display for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One variation's result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseOutcome {
    /// Stable case id: `"<index entry>#<testcase name>#<ordinal>"`.
    pub id: String,
    /// Index entry that referenced the testcase.
    pub testcase_uri: String,
    /// Testcase document path, suite-relative (absent when it did not resolve).
    pub testcase: Option<String>,
    /// Testcase `name` attribute, empty when the testcase did not parse.
    pub name: String,
    /// Instance reference of this variation.
    pub instance: Option<String>,
    /// Outcome.
    pub status: Status,
    /// Expected XBRL error codes, sorted and deduplicated.
    pub expected: Vec<String>,
    /// Reported rule ids, sorted and deduplicated.
    pub actual: Vec<String>,
}

/// Deterministic summary of one suite run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuiteReport {
    /// Canonical suite directory the run was confined to.
    pub root: PathBuf,
    /// Per-variation outcomes in deterministic order.
    pub cases: Vec<CaseOutcome>,
}

impl SuiteReport {
    /// Variations whose outcome matched `<result>`.
    #[must_use]
    pub fn passed(&self) -> usize {
        self.count(Status::Passed)
    }

    /// Variations whose outcome contradicted `<result>`.
    #[must_use]
    pub fn failed(&self) -> usize {
        self.count(Status::Failed)
    }

    /// Variations that could not be decided.
    #[must_use]
    pub fn unsupported(&self) -> usize {
        self.count(Status::Unsupported)
    }

    /// Variations whose suite input was unusable.
    #[must_use]
    pub fn errored(&self) -> usize {
        self.count(Status::Errored)
    }

    /// Total variations.
    #[must_use]
    pub fn total(&self) -> usize {
        self.cases.len()
    }

    /// Outcome of the case with `id`, when present.
    #[must_use]
    pub fn case(&self, id: &str) -> Option<&CaseOutcome> {
        self.cases.iter().find(|case| case.id == id)
    }

    fn count(&self, status: Status) -> usize {
        self.cases.iter().filter(|c| c.status == status).count()
    }

    /// True only when nothing errored. Failed and unsupported variations are
    /// decided outcomes and do not make a run unclean, but they are never
    /// reported as passed.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.errored() == 0
    }
}

/// Runs the suite rooted at `dir` with the default index ([`DEFAULT_INDEX`]).
///
/// # Errors
///
/// A typed [`Diagnostic`] when the root is not a directory, the index cannot be
/// opened or parsed, or a suite-wide budget ([`SuitesLimits::max_index_entries`],
/// [`SuitesLimits::max_testcases`], [`SuitesLimits::max_variations`]) is
/// exhausted. Per-testcase and per-variation problems never stop the run; they
/// become [`Status::Errored`] or [`Status::Unsupported`] outcomes.
pub fn run_suite(dir: impl AsRef<Path>) -> Result<SuiteReport, Diagnostic> {
    run_suite_with_index(dir.as_ref(), DEFAULT_INDEX, &SuitesLimits::default())
}

/// Runs the suite rooted at `dir` using `index`, a suite-relative reference.
///
/// Same error contract as [`run_suite`].
pub fn run_suite_with_index(
    dir: impl AsRef<Path>,
    index: &str,
    limits: &SuitesLimits,
) -> Result<SuiteReport, Diagnostic> {
    let dir = dir.as_ref();
    let root = std::fs::canonicalize(dir).map_err(|e| {
        diagnostic(
            rules::SUITE_ROOT_NOT_ACCESSIBLE,
            format!("suite root {dir:?} is not accessible: {e}"),
        )
    })?;
    if !root.is_dir() {
        return Err(diagnostic(
            rules::SUITE_ROOT_NOT_ACCESSIBLE,
            format!("suite root {dir:?} is not a directory"),
        ));
    }
    let mut problems = Vec::new();
    let Some(index_path) = paths::resolve_local(&root, "", index, &mut problems) else {
        let error = problems.into_iter().next().unwrap_or_else(|| {
            diagnostic(
                rules::NOT_FOUND,
                format!("suite index {index:?} is missing"),
            )
        });
        return Err(error);
    };
    let index_base = relative_dir(&root, &index_path);
    let entries = {
        let file = std::fs::File::open(&index_path).map_err(|e| {
            diagnostic(
                rules::SUITE_ROOT_NOT_ACCESSIBLE,
                format!("cannot open suite index {index_path:?}: {e}"),
            )
        })?;
        suite::parse_index(file, limits)?
    };

    let mut runner = Runner {
        root: root.clone(),
        limits,
        cases: Vec::new(),
    };
    for entry in entries {
        runner.run_entry(&index_base, &entry.uri)?;
    }
    Ok(SuiteReport {
        root,
        cases: runner.cases,
    })
}

/// Directory part of a suite-relative reference.
fn parent_dir(reference: &str) -> String {
    reference
        .rsplit_once('/')
        .map_or(String::new(), |(dir, _)| dir.to_owned())
}

/// `base` joined with `dir`; either may be empty.
fn combine(base: &str, dir: &str) -> String {
    match (base.is_empty(), dir.is_empty()) {
        (true, _) => dir.to_owned(),
        (false, true) => base.to_owned(),
        (false, false) => format!("{base}/{dir}"),
    }
}

fn relative_dir(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .ok()
        .and_then(|rel| rel.to_str())
        .map_or(String::new(), parent_dir)
}

fn relative_path(root: &Path, path: &Path) -> Option<String> {
    path.strip_prefix(root)
        .ok()
        .and_then(|rel| rel.to_str())
        .map(str::to_owned)
}

struct Runner<'a> {
    root: PathBuf,
    limits: &'a SuitesLimits,
    cases: Vec<CaseOutcome>,
}

impl Runner<'_> {
    fn over_budget(&self) -> Option<Diagnostic> {
        (self.cases.len() >= self.limits.max_variations).then(|| {
            diagnostic(
                rules::LIMIT_EXCEEDED,
                format!(
                    "suite produced more than {} variations",
                    self.limits.max_variations
                ),
            )
        })
    }

    fn run_entry(&mut self, index_base: &str, entry: &str) -> Result<(), Diagnostic> {
        if self.cases.len() >= self.limits.max_testcases {
            return Err(diagnostic(
                rules::LIMIT_EXCEEDED,
                format!(
                    "suite has more than {} testcase documents",
                    self.limits.max_testcases
                ),
            ));
        }
        let mut problems = Vec::new();
        let Some(path) = paths::resolve_local(&self.root, index_base, entry, &mut problems) else {
            self.cases.push(errored(entry, None, "", None, &problems));
            return Ok(());
        };
        let testcase_rel = relative_path(&self.root, &path);
        let testcase_base = testcase_rel.as_deref().map_or(String::new(), parent_dir);
        let parsed = std::fs::File::open(&path)
            .map_err(|e| {
                diagnostic(
                    rules::NOT_FOUND,
                    format!("cannot open testcase {entry:?}: {e}"),
                )
            })
            .and_then(|file| suite::parse_testcase(file, self.limits));
        let parsed = match parsed {
            Ok(parsed) => parsed,
            Err(error) => {
                self.cases
                    .push(errored(entry, testcase_rel.as_deref(), "", None, &[error]));
                return Ok(());
            }
        };
        if parsed.run.instances.is_empty() {
            let error = diagnostic(
                rules::INVALID_STRUCTURE,
                "testcase <data> has no instance reference",
            );
            self.cases.push(errored(
                entry,
                testcase_rel.as_deref(),
                &parsed.name,
                None,
                &[error],
            ));
            return Ok(());
        }
        for (ordinal, instance_ref) in parsed.run.instances.iter().enumerate() {
            if let Some(error) = self.over_budget() {
                return Err(error);
            }
            let outcome = self.run_variation(
                entry,
                testcase_rel.as_deref(),
                &testcase_base,
                &parsed,
                instance_ref,
                ordinal,
            );
            self.cases.push(outcome);
        }
        Ok(())
    }

    fn run_variation(
        &self,
        entry: &str,
        testcase_rel: Option<&str>,
        testcase_base: &str,
        parsed: &Testcase,
        instance_ref: &str,
        ordinal: usize,
    ) -> CaseOutcome {
        let base = CaseOutcome {
            id: format!("{entry}#{}#{ordinal}", parsed.name),
            testcase_uri: entry.to_owned(),
            testcase: testcase_rel.map(str::to_owned),
            name: parsed.name.clone(),
            instance: Some(instance_ref.trim().to_owned()),
            status: Status::Errored,
            expected: sorted(parsed.expected.codes()),
            actual: Vec::new(),
        };
        match self.execute(testcase_base, parsed, instance_ref) {
            Ok(report) => classify(base, &parsed.expected, report),
            Err(diagnostics) => CaseOutcome {
                actual: rule_ids(&diagnostics),
                ..base
            },
        }
    }

    /// Runs the validator over one variation. `Err` carries load-time
    /// diagnostics; `Ok` is the validator report.
    fn execute(
        &self,
        testcase_base: &str,
        parsed: &Testcase,
        instance_ref: &str,
    ) -> Result<ValidationReport, Vec<Diagnostic>> {
        let mut problems = Vec::new();
        let instance_path =
            paths::resolve_local(&self.root, testcase_base, instance_ref, &mut problems)
                .ok_or_else(|| std::mem::take(&mut problems))?;
        let instance = load_instance(&instance_path, &self.limits.xml)?;
        let dts = load_dts(
            &self.root,
            testcase_base,
            &parsed.run,
            &instance,
            &self.limits.dts,
        )?;
        let validator = Validator::new(self.limits.rule_set, self.limits.validation);
        Ok(validator.validate(&instance, dts.as_ref()))
    }
}

fn load_instance(path: &Path, limits: &Limits) -> Result<Instance, Vec<Diagnostic>> {
    let file = std::fs::File::open(path).map_err(|e| {
        vec![diagnostic(
            rules::NOT_FOUND,
            format!("cannot open instance {}: {e}", path.display()),
        )]
    })?;
    parse_instance(file, limits.clone()).map_err(|error| vec![error])
}

/// Loads the DTS for one run: every `<schema>` of the testcase, or, when there
/// is none, the schemaRef of the instance. Schema references are confined to the
/// suite root before the taxonomy resolver sees them; a schema the SDK cannot
/// load marks the variation unsupported rather than failing the instance.
fn load_dts(
    root: &Path,
    testcase_base: &str,
    run: &suite::Run,
    instance: &Instance,
    limits: &DtsLimits,
) -> Result<Option<Dts>, Vec<Diagnostic>> {
    let references: Vec<String> = if run.schemas.is_empty() {
        instance
            .schema_refs
            .iter()
            .map(|schema_ref| combine(testcase_base, schema_ref.href.trim()))
            .collect()
    } else {
        run.schemas
            .iter()
            .map(|schema| combine(testcase_base, schema.trim()))
            .collect()
    };
    if references.is_empty() {
        return Ok(None);
    }
    let first = references.first().expect("non-empty");
    let mut problems = Vec::new();
    let Some(path) = paths::resolve_local(root, "", first, &mut problems) else {
        return Err(problems);
    };
    let mut builder = DtsBuilder::new(root).map_err(|error| vec![error])?;
    builder.limits(limits.clone());
    let entry = relative_path(root, &path).unwrap_or_else(|| first.clone());
    match builder.discover(&entry) {
        Ok(dts) => Ok(Some(dts)),
        Err(error) => Err(vec![Diagnostic::new(
            xbrl_core::diagnostic::RuleId::new(rules::UNSUPPORTED_STRUCTURE)
                .expect("static rule id"),
            error.severity(),
            format!("DTS {entry:?} could not be loaded by the SDK: {error}"),
            error.span(),
        )]),
    }
}

fn rule_ids(diagnostics: &[Diagnostic]) -> Vec<String> {
    sorted(
        diagnostics
            .iter()
            .map(|d| d.rule().as_str().to_owned())
            .collect(),
    )
}

fn classify(
    mut base: CaseOutcome,
    expected: &ExpectedResult,
    report: ValidationReport,
) -> CaseOutcome {
    base.actual = sorted(
        report
            .findings()
            .iter()
            .map(|d| d.rule().as_str().to_owned())
            .collect(),
    );
    base.status = match expected {
        ExpectedResult::Table { .. } => {
            base.actual.push(rules::UNSUPPORTED_STRUCTURE.to_owned());
            base.actual = sorted(base.actual);
            Status::Unsupported
        }
        ExpectedResult::Valid => {
            if report
                .findings()
                .iter()
                .any(|d| is_undecided_rule(d.rule().as_str()))
            {
                Status::Unsupported
            } else if report.is_clean() {
                Status::Passed
            } else {
                Status::Failed
            }
        }
        ExpectedResult::Errors { codes } => {
            let mapped: Option<Vec<&'static str>> = codes
                .iter()
                .map(|code| code_map::rule_id_for(code))
                .collect();
            match mapped {
                None => {
                    base.actual.push(rules::UNSUPPORTED_ERROR_CODE.to_owned());
                    base.actual = sorted(base.actual);
                    Status::Unsupported
                }
                Some(mapped)
                    if mapped
                        .iter()
                        .all(|rule| base.actual.iter().any(|a| a == rule)) =>
                {
                    Status::Passed
                }
                Some(_) => Status::Failed,
            }
        }
    };
    base
}

/// Rule ids that mean "the SDK did not decide this document".
fn is_undecided_rule(rule: &str) -> bool {
    rule == xbrl_validate::rules::UNSUPPORTED || rule == xbrl_validate::rules::LIMIT_EXCEEDED
}

fn errored(
    entry: &str,
    testcase: Option<&str>,
    name: &str,
    instance: Option<&str>,
    problems: &[Diagnostic],
) -> CaseOutcome {
    CaseOutcome {
        id: format!("{entry}#{name}#0"),
        testcase_uri: entry.to_owned(),
        testcase: testcase.map(str::to_owned),
        name: name.to_owned(),
        instance: instance.map(str::to_owned),
        status: Status::Errored,
        expected: Vec::new(),
        actual: rule_ids(problems),
    }
}

fn sorted(items: Vec<String>) -> Vec<String> {
    let set: BTreeSet<String> = items.into_iter().collect();
    set.into_iter().collect()
}
