# Authored conformance smoke suite

Provenance: **authored** for this repository from the XBRL 2.1 Recommendation
2003-12-31 with errata through 2013-02-20 (§3 namespaces, §4.7 `contextRef`
resolution) and the XBRL conformance-suite document style
(`http://xbrl.org/2006/conformance`: `testcases`, `testcase`, `data`,
`instance`, `schema`, `result`, `error`). No official suite content is copied,
vendored or claimed; see [`../conformance-suites.md`](../conformance-suites.md)
for the provenance rule and the record template for an external suite.

This suite exists to exercise the four outcome paths of
`xbrl-conformance` end to end. It is **not** a conformance test of any
specification and its pass counts say nothing about standards coverage.

| File | Testcase name | Expected outcome | Why |
|---|---|---|---|
| `pass.xml` | `smoke-pass` | `passed` | Valid instance + local DTS; `<result/>` and the validator reports nothing. |
| `fail.xml` | `smoke-resolved-reference` | `passed` | Fact with an undefined `contextRef`; the declared `xbrl:idUnresolved` maps to `xbrl-validate:unresolved-reference`. |
| `expected-failure.xml` | `smoke-failed-outcome` | `failed` | The instance is clean but the testcase claims `xbrl:idUnresolved`; the suite and the SDK disagree. |
| `unsupported.xml` | `smoke-unsupported` | `unsupported` | Declares `xbrldie:PrimaryItemDimensionallyInvalidError` (XBRL Dimensions), for which the SDK has no equivalent; never counted as passed. |
| `empty-expectation.xml` | `smoke-empty-expectation` | `errored` | Declares `<error/>` with no code — a broken expectation. It is **not** read as "no error expected" (which would report the clean instance as passed); the runner reports `xbrl-conformance:empty-expectation`. |
| `errored.xml` | `smoke-errored` | `errored` | `<result>` is never closed; the bounded reader reports `xbrl-xml:malformed`. |

`dts/smoke.xsd` is the shared local schema, `dts/pass-instance.xml` and
`dts/unresolved-instance.xml` the instances. `errored.xml` is deliberately not
well-formed and must stay that way.

Exact expectations live in `crates/xbrl-conformance/tests/smoke_suite.rs`
(counts: 6 variations, 2 passed, 1 failed, 1 unsupported, 2 errored, not clean).
