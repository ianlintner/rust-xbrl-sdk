# Architecture and dependency boundaries

Status: **milestones 1–7 implemented (bounded slices); milestone 8 records
integration, benchmark provenance and limitations** (PLAN.md). `xbrl-core` holds
the typed syntax model, `xbrl-xml` provides bounded XML/instance extraction, and
`xbrl-taxonomy`, `xbrl-validate`, `xbrl-render`, `xbrl-inline` and `xbrl-cli` implement the MVP
slices plus the XB-NEXT inline slice. `xbrl-inline` now extracts a bounded
first slice of iXBRL; it is not a conformance implementation. This is **not** XBRL conformance;
[support-matrix.md](support-matrix.md) lists the exact scope.

## Crates and their allowed dependencies

| Crate | May depend on | Milestone |
|---|---|---|
| `xbrl-core` | — (workspace root of the graph) | 1, 3 |
| `xbrl-xml` | `xbrl-core` (external quick-xml, chrono) | 2, 3 |
| `xbrl-taxonomy` | `xbrl-core`, `xbrl-xml` | 4 |
| `xbrl-inline` | `xbrl-core`, `xbrl-xml` | post-MVP (XB-NEXT 6) |
| `xbrl-validate` | `xbrl-core`, `xbrl-xml`, `xbrl-taxonomy` | 5 |
| `xbrl-render` | `xbrl-core`, `xbrl-taxonomy` | 6 |
| `xbrl-cli` | `xbrl-core`, `xbrl-xml`, `xbrl-taxonomy`, `xbrl-validate`, `xbrl-render`, `xbrl-conformance`, `xbrl-inline` | 7, XB-NEXT 2, 6 |
| `xbrl-conformance` | `xbrl-core`, `xbrl-xml`, `xbrl-taxonomy`, `xbrl-validate` | XB-NEXT |

Rules that make the boundaries load-bearing:

1. **No cycles, no upward edges.** `xbrl-core` is depended on, never depending.
   Validation and rendering are terminal: nothing in the workspace depends on
   `xbrl-validate`, `xbrl-render` or `xbrl-cli`.
2. **Parsing is not validation.** `xbrl-xml` produces syntax-level events and
   `xbrl-core` holds the typed model; neither decides whether a document is
   valid. Validity is only ever decided in `xbrl-validate`.
3. **Rendering never re-parses.** `xbrl-render` formats the typed model. If a
   renderer needs source text it is missing, the model is incomplete — fix the
   model, not the renderer.
4. **One diagnostic shape.** Every crate reports findings as
   `xbrl_core::diagnostic::Diagnostic` with a stable `RuleId`, a `Severity` and an
   optional `SourceSpan` (byte offsets). No crate invents a second error type for
   user-visible problems, and no rule id is renamed without treating it as a
   breaking change (consumers filter on it).
5. **Fail closed.** A construct the SDK does not implement must be reported as
   unsupported — never silently accepted and never counted as passing. `xbrl`
   emits `xbrl-validate:unsupported` when validation is requested without a DTS
   and treats unknown subcommands as usage errors; it never prints an empty
   success for work it did not do.

   `xbrl-conformance` follows the same rule at suite level: an expected XBRL
   error code with no `xbrl-validate:*` equivalent, a `<table>` result, or an
   explicit `xbrl-validate:unsupported` finding makes the variation
   `unsupported`, and a reference that leaves the suite directory, names a
   remote URI or fails a reader limit is `errored` — neither is ever `passed`.
   See the ADR note below.
6. **No remote I/O by default.** Resolvers read local files only; any future
   network path is opt-in, explicitly bounded (size, depth, cycles) and
   documented.
7. **One canonical graph traversal.** `xbrl-taxonomy::Dts::graph_*` is the single
   relationship walker. `presentation_*` and `calculation_*` helpers only fix the
   `LinkbaseKind`; they are not parallel traversal implementations. A
   `GraphChild` carries the resolved concept plus one `Relationship`, and arc
   order, weight and preferred label are read through `GraphChild::edge()` so no
   copied edge fields can drift. `xbrl-render` builds its own presentation row
   state from the typed `RenderInput` (ELR partition, input-order ties and
   `[cycle]` / `[already shown]` markers) under rule 3; it does not duplicate a
   second DTS graph walk. Definition linkbases are the exception by design:
   `xbrl-taxonomy::dimensions` interprets the XBRL Dimensions 1.0 arcroles into
   a typed `DimensionModel` (`Dts::dimensions()`; the discovery pass lives in
   the private `dimensions_build` module and reports malformed dimensional
   constructs as typed rule ids), while the definition arcs
   stay in `Dts::relationships()` with `LinkbaseKind::Definition` for
   provenance. No other crate reads `LinkbaseKind::Definition`, so the edge
   stays one-directional. Instance-side dimensional content flows the same way:
   `xbrl-xml` types the `xbrldi` member elements into `Context::dimensions` in
   `xbrl-core`, and `xbrl-validate` is the only crate that decides whether those
   aspects are valid against `Dts::dimensions()`; no syntax layer decides
   dimensional validity. Rendering (ticket 5) also reads `Dts::dimensions()` through
   `RenderInput::dimensions` to lay out axes per `(concept, context)`:
   declaration order, primary item and member QName are used for display only
   and never declare a fact valid. The dependency stays one-directional (`xbrl-render` → `xbrl-taxonomy`).

## Test and fixture strategy

* Behavior lives behind unit tests inside each crate (`#[cfg(test)]`) plus
  integration tests under `crates/*/tests/`.
* Cross-crate or data-driven expectations live in `fixtures/`, text-first, with
  provenance recorded per PLAN.md and `fixtures/README.md`. Fixtures are vendored
  only after a license review; until then they stay `authored`.
* Fixture-driven tests assert a specific failure *kind*, not merely "an error
  occurred" — see `crates/xbrl-core/tests/qname_fixtures.rs`.
* Benchmarks use criterion (`cargo bench -p xbrl-core`) over the same fixtures.
  CI only builds them (`--no-run`); there is no performance claim until a
  baseline is recorded with reproducible provenance (PLAN.md milestone 8).

## ADR: `xbrl-inline` extracts; `xbrl-xml` types (XB-NEXT 6)

Context: iXBRL needs an attack-surface boundary distinct from XBRL 2.1 XML —
XHTML wrapper markup, scripts, remote references and `ix:continuation` chains —
but the typed instance model must stay identical so `xbrl-validate` and
`xbrl-render` need no second implementation.

Decision: `xbrl-inline` reads the XHTML with the shared bounded
`xbrl_xml::reader::XmlReader` and the same [`limits::Limits`](../crates/xbrl-xml/src/limits.rs),
rejects scripts/remote references/DOCTYPE/nested hostile constructs with
`xbrl-inline:*` diagnostics, and copies hidden contexts/units/schemaRefs plus
synthesized item facts into an XBRL 2.1 instance. `xbrl_xml::instance::parse_instance`
then produces the typed `Instance`. The edge `xbrl-cli → xbrl-inline` is
one-directional and additive: nothing else depends on `xbrl-inline`, and
`xbrl-inline` depends only on `xbrl-core` and `xbrl-xml`. Unsupported inline
constructs (`ix:tuple`, `ix:footnote`, `ix:exclude`, unmapped formats) report
`xbrl-inline:unsupported`; they are never silently dropped. Before a fact is
synthesized, its `@name` is checked as a lexical `NCName:NCName` QName and its
prefix resolved against the namespace bindings in scope at that fact's own
start tag (tracked with a scoped stack), so decoded entities cannot inject
markup, sibling rebinding cannot change an earlier fact's concept, and inner
default declarations cannot leak into the synthesized root. Numeric scaling is
exact string arithmetic with `scale` limited to -99..=99 so no single attribute
can defeat the shared limits; leading-dot decimals keep their leading zero-less
form, and `ixt:numcomma`/`ixt:numcommadot` follow Transformation Registry 1 with
the prefix resolved against its namespace URI.

## ADR: `xbrl-conformance` runs suites, it does not decide validity

Context: the SDK needs evidence about which conformance-suite variations it can
actually execute. XB-NEXT ticket 1 asked for a runner behind the existing
public `xbrl-validate` API, with no CLI yet.

Decision:

* One library crate, `crates/xbrl-conformance`, depending on
  `xbrl-core`, `xbrl-xml`, `xbrl-taxonomy` and `xbrl-validate`. The edge is
  one-directional — nothing depends on `xbrl-conformance` except the terminal
  `xbrl-cli`, which wires it as `xbrl conformance --suite DIR` (XB-NEXT ticket
  2). `xbrl-conformance` never depends on `xbrl-cli`, and no other crate gains
  an edge.
* The crate parses suite documents with the bounded `xbrl-xml` reader
  (`xbrl_xml::reader::XmlReader`) rather than a second XML stack, so entities,
  DOCTYPE, encoding, depth, token and size limits and typed diagnostics are the
  same ones every other document goes through.
* It never re-implements a rule. Every variation goes through
  `xbrl_validate::Validator::validate` and the outcome is derived only from its
  findings plus the expected `<result>`.
* Outcome vocabulary is fixed at four values — `passed`, `failed`,
  `unsupported`, `errored`. Expected XBRL error codes are mapped to
  `xbrl-validate:*` rule ids by a small explicit table; an unmapped code is
  `unsupported`, never `passed`. `SuiteReport::is_clean()` is true only when
  `errored == 0`, so it cannot hide a failed or unsupported run.
* A `<result>` is only read as "no error expected" when it is empty. A result
  that declares an empty `<error/>` or a `<table>` with no `<tr>` is a broken
  expectation and is reported `errored` with
  `xbrl-conformance:empty-expectation` — it is never folded into `Valid` and
  so can never be reported `passed`.
* A variation whose inputs exist but cannot be decided — a schema reference the
  runner cannot confine or load, a DTS `xbrl-taxonomy` cannot discover, or a
  validator report carrying `xbrl-validate:unsupported` /
  `xbrl-validate:limit-exceeded` while a mapped rule is missing — is `unsupported`
  with `xbrl-conformance:undecided`, not `errored`. `errored` is reserved for
  unusable input (malformed testcase, escaping reference, unreadable or
  unparsable instance) and for a `<table>`-less, `<error>`-less result.
* `schemaRef` hrefs of an instance that the testcase's `<data>` does not
  override resolve against the instance's own directory; `<schema>` entries
  resolve against the testcase's directory. Every entry schema is discovered so
  an unloadable one fails the variation closed instead of being ignored. The
  documented gap: `xbrl-taxonomy` has no way to union two discovered DTS values,
  so only the first entry schema supplies concepts to the validator (all are
  still checked for loadability).
* Suite input is confined: references are resolved lexically before I/O,
  `..` escapes and absolute paths are rejected, non-`file` schemes are rejected,
  the canonical path must stay under the canonical root (symlink-safe), and the
  index, testcase, instance and schema budgets are explicit and fail closed.
  The testcase budget counts testcase documents, not the variations they
  contain.

Consequences: suite coverage is reported per variation and may stay at
`unsupported` for whole families (Dimensions, Inline, Formula, calculations 1.1)
until the corresponding validator rules exist. Real XBRL-CONF testcase documents
use `<result expected="…">`, `<xsd>` and readMeFirst attributes that this
runner does not interpret, so ticket 1 reports those variations as
`unsupported`/`errored` structure rather than judging them. The support matrix
keeps its "0 executed suite cases" statement for every standard: this ticket adds
the runner and an authored smoke suite, not evidence about standards.

## Adding a crate

Add it to `[workspace.members]` and `[workspace.dependencies]`, inherit
`version`/`edition`/`rust-version`/`license` from `[workspace.package]`, opt into
`[lints] workspace = true`, add the crate's row to the table above, and state its
boundary in the module-level docs. Keep `unsafe_code = "forbid"` and
`missing_docs = "warn"` intact.
