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
//!   the report, `Unsupported` when a mapped rule is missing but the report
//!   carries an `xbrl-validate:unsupported` or `xbrl-validate:limit-exceeded`
//!   finding (the SDK did not decide the document, so a disagreement proves
//!   nothing), and `Failed` when a mapped rule is missing and the run did decide
//!   the document.
//! * `expected = <table>`: `Unsupported`; cell comparison is not implemented.
//! * A testcase that cannot be parsed, has a broken expectation (an empty
//!   `<error>`, a `<table>` with no row), whose references escape the suite, or
//!   whose instance cannot be read yields one `Errored` variation carrying the
//!   violating diagnostics.
//! * An input that exists but which the runner or the SDK cannot decide yields
//!   one `Unsupported` variation carrying [`rules::UNDECIDED`]: a schema
//!   reference that does not resolve or does not load, a DTS the SDK cannot
//!   discover, or a validator report carrying an `xbrl-validate:unsupported` /
//!   `xbrl-validate:limit-exceeded` finding that leaves the case undecided. A
//!   testcase with more than one `<data>` run is outside the supported
//!   structure and is `Errored`, never judged against one of its runs.
//!
//! # Known gaps
//!
//! * A testcase with several `<schema>` entries has every schema checked for
//!   loadability, but only the first supplies concepts to the validator:
//!   `xbrl-taxonomy` exposes no way to union two discovered DTS values.
//! * An instance that the parser rejects with
//!   `xbrl-xml:limit-depth` is reported as `Errored`, not `Unsupported`: the
//!   instance extractor reports a depth budget through the same channel as
//!   malformed input.
//! * The SDK validator's calendar arithmetic can miss a time value whose
//!   fractional seconds carry trailing zeros; that finding is surfaced as its
//!   own `xbrl-validate:*` id, not reinterpreted here.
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
use crate::suite::{ExpectedResult, Testcase, TestcaseError};

/// File name of the suite index inside a suite directory.
pub const DEFAULT_INDEX: &str = "testcases.xml";

/// Resource budgets for one suite run. Exceeding a suite-wide budget fails the
/// run with [`rules::LIMIT_EXCEEDED`]; per-document limits come from
/// [`Limits`], [`SuitesLimits::max_schemas`], [`DtsLimits`] and
/// [`ValidationLimits`].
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
    /// Maximum schema files one variation may name (in `<data>` or through its
    /// instance's `schemaRef`s). Default: 256.
    pub max_schemas: usize,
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
            max_schemas: 256,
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
    /// equivalent, a table result, a DTS the SDK could not load, or an explicit
    /// `xbrl-validate:unsupported`/`limit-exceeded` finding. Never counted as
    /// passed.
    Unsupported,
    /// The suite itself is unusable for this variation: malformed testcase,
    /// broken expectation, escaping reference, unreadable or unparsable input
    /// file.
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
        testcase_documents: 0,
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
    /// Testcase documents opened so far; the [`SuitesLimits::max_testcases`]
    /// budget counts documents, not the variations they contain.
    testcase_documents: usize,
}

impl Runner<'_> {
    fn variation_budget(&self) -> Option<Diagnostic> {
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
        if self.testcase_documents >= self.limits.max_testcases {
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
        self.testcase_documents += 1;
        let testcase_rel = relative_path(&self.root, &path);
        let testcase_base = testcase_rel.as_deref().map_or(String::new(), parent_dir);
        let parsed = std::fs::File::open(&path)
            .map_err(|e| {
                Box::new(TestcaseError {
                    name: String::new(),
                    description: None,
                    diagnostic: diagnostic(
                        rules::NOT_FOUND,
                        format!("cannot open testcase {entry:?}: {e}"),
                    ),
                })
            })
            .and_then(|file| suite::parse_testcase(file, self.limits));
        let parsed = match parsed {
            Ok(parsed) => parsed,
            Err(error) => {
                self.cases.push(errored(
                    entry,
                    testcase_rel.as_deref(),
                    &error.name,
                    None,
                    &[error.diagnostic],
                ));
                return Ok(());
            }
        };
        for (ordinal, instance_ref) in parsed.run.instances.iter().enumerate() {
            if let Some(error) = self.variation_budget() {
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

    fn case_base(
        &self,
        entry: &str,
        testcase_rel: Option<&str>,
        parsed: &Testcase,
        instance_ref: &str,
        ordinal: usize,
    ) -> CaseOutcome {
        CaseOutcome {
            id: format!("{entry}#{}#{ordinal}", parsed.name),
            testcase_uri: entry.to_owned(),
            testcase: testcase_rel.map(str::to_owned),
            name: parsed.name.clone(),
            instance: Some(instance_ref.trim().to_owned()),
            status: Status::Errored,
            expected: sorted(parsed.expected.codes()),
            actual: Vec::new(),
        }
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
        let base = self.case_base(entry, testcase_rel, parsed, instance_ref, ordinal);
        match self.execute(testcase_base, parsed, instance_ref) {
            Ok(report) => classify(base, &parsed.expected, report),
            Err(Outcome::Undecided(diagnostics)) => CaseOutcome {
                status: Status::Unsupported,
                actual: sorted(
                    std::iter::once(rules::UNDECIDED.to_owned())
                        .chain(rule_ids(&diagnostics))
                        .collect(),
                ),
                ..base
            },
            Err(Outcome::Errored(diagnostics)) => CaseOutcome {
                actual: rule_ids(&diagnostics),
                ..base
            },
        }
    }

    /// Runs the validator over one variation; `Ok` is the validator report.
    fn execute(
        &self,
        testcase_base: &str,
        parsed: &Testcase,
        instance_ref: &str,
    ) -> Result<ValidationReport, Outcome> {
        let mut problems = Vec::new();
        let instance_path =
            paths::resolve_local(&self.root, testcase_base, instance_ref, &mut problems)
                .ok_or(Outcome::Errored(problems))?;
        let instance = load_instance(&instance_path, &self.limits.xml).map_err(Outcome::Errored)?;
        let resolved_instance = relative_path(&self.root, &instance_path);
        let instance_base = resolved_instance
            .as_deref()
            .map_or_else(|| instance_ref.trim().to_owned(), parent_dir);
        let dts = self
            .load_dts(testcase_base, &instance_base, parsed, &instance)
            .map_err(Outcome::Undecided)?;
        let validator = Validator::new(self.limits.rule_set, self.limits.validation);
        Ok(validator.validate(&instance, dts.as_ref()))
    }

    /// Loads the DTS for one run: every `<schema>` of the testcase, or, when
    /// there is none, every `schemaRef` of the instance. `<data>` references are
    /// relative to the testcase document, `schemaRef` hrefs to the instance. A DTS
    /// reference must resolve inside the suite ([`rules::PATH_ESCAPE`],
    /// [`rules::REMOTE_URI`]). Every reference is confined to the suite root
    /// before the taxonomy resolver sees it, and every entry schema is
    /// discovered together; `xs:include`/`xs:import` reach further documents.
    ///
    /// A reference the runner refuses or a schema the SDK cannot load is
    /// returned as an undecided diagnostic: the variation is reported
    /// unsupported, never passed and never errored.
    fn load_dts(
        &self,
        testcase_base: &str,
        instance_base: &str,
        parsed: &Testcase,
        instance: &Instance,
    ) -> Result<Option<Dts>, Vec<Diagnostic>> {
        let (base, references): (&str, Vec<&str>) = if parsed.run.schemas.is_empty() {
            (
                instance_base,
                instance
                    .schema_refs
                    .iter()
                    .map(|schema_ref| schema_ref.href.trim())
                    .filter(|href| !href.is_empty())
                    .collect(),
            )
        } else {
            (
                testcase_base,
                parsed.run.schemas.iter().map(|s| s.trim()).collect(),
            )
        };
        if references.is_empty() {
            return Ok(None);
        }
        if references.len() > self.limits.max_schemas {
            return Err(vec![diagnostic(
                rules::LIMIT_EXCEEDED,
                format!(
                    "variation names {} schemas, more than the {} accepted",
                    references.len(),
                    self.limits.max_schemas
                ),
            )]);
        }
        let mut paths = Vec::new();
        for reference in references {
            let mut problems = Vec::new();
            let Some(path) = paths::resolve_local(&self.root, base, reference, &mut problems)
            else {
                let mut diagnostics = vec![diagnostic(
                    rules::UNDECIDED,
                    format!("schema reference {reference:?} cannot be loaded by the runner"),
                )];
                diagnostics.extend(problems);
                return Err(diagnostics);
            };
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        let mut builder = DtsBuilder::new(&self.root).map_err(|error| vec![error])?;
        builder.limits(self.limits.dts.clone());
        let mut dts: Option<Dts> = None;
        for path in paths {
            let entry =
                relative_path(&self.root, &path).unwrap_or_else(|| path.display().to_string());
            let discovered = builder.discover(&entry).map_err(|error| {
                vec![Diagnostic::new(
                    xbrl_core::diagnostic::RuleId::new(rules::UNDECIDED).expect("static rule id"),
                    error.severity(),
                    format!("DTS {entry:?} could not be loaded by the SDK: {error}"),
                    error.span(),
                )]
            })?;
            // Every entry schema must load; the first one supplies the concepts
            // the validator resolves against. `xbrl-taxonomy` exposes no way to
            // union two discovered DTS values, so further schemas are validated
            // for loadability and their concepts are not merged.
            if dts.is_none() {
                dts = Some(discovered);
            }
        }
        Ok(dts)
    }
}

/// Why one variation produced no validator report.
enum Outcome {
    /// The input exists but the runner or the SDK cannot decide it.
    Undecided(Vec<Diagnostic>),
    /// The suite input is unusable (escaping reference, unreadable or malformed
    /// file).
    Errored(Vec<Diagnostic>),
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
    let undecided = report
        .findings()
        .iter()
        .any(|d| is_undecided_rule(d.rule().as_str()));
    if undecided {
        base.actual.push(rules::UNDECIDED.to_owned());
        base.actual = sorted(base.actual);
    }
    base.status = match expected {
        ExpectedResult::Table { .. } => {
            base.actual.push(rules::UNSUPPORTED_STRUCTURE.to_owned());
            base.actual = sorted(base.actual);
            Status::Unsupported
        }
        ExpectedResult::Valid => {
            if undecided {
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
                Some(_) if undecided => Status::Unsupported,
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
