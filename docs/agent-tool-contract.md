# Agent tool contract (CLI, machine-readable)

Status: **implemented as the `xbrl` CLI with `--json`**. It is *not* an MCP
server. An MCP wrapper, if built later, must be a thin layer over exactly these
deterministic operations. No operation uses an AI model to reach a validation
verdict, and none performs network access.

Envelope schema: [`cli-result.schema.json`](cli-result.schema.json), id
`xbrl-sdk/cli-result/v1` (JSON Schema draft 2020-12; JSON per RFC 8259).
Instance semantics follow XBRL 2.1 (REC 2003-12-31, errata 2013-02-20).
Fixture provenance: [`../fixtures/README.md`](../fixtures/README.md).
A breaking change to field names or vocabulary requires a new schema id.

## Operations

| Operation | Command | Purpose |
| --- | --- | --- |
| parse | `xbrl --json parse INSTANCE [--input-kind xml\|inline]` | Typed-model counts; parse failures as diagnostics |
| validate | `xbrl --json validate INSTANCE [--input-kind xml\|inline] [--dts DIR --entry REF]` | Rule engine in `xbrl-validate` |
| render | `xbrl --json render INSTANCE [--input-kind xml\|inline] --dts DIR --entry REF [--format text\|html\|csv]` | Presentation tables from the typed model; resolvable dimensional contexts get an axis row, unresolvable ones an explicit unsupported cell |
| conformance | `xbrl --json conformance --suite DIR` | Per-variation outcomes for a local, already-unpacked suite directory (`testcases.xml`); counts and one entry per case |

`--json` may appear anywhere. All paths are local; `--dts` is a local directory
and `--entry` a path inside it, `--suite` a local suite directory. Nothing is
downloaded, and no official suite is vendored in this repository.

## Result and exit semantics

Stdout carries exactly one JSON line; stderr is empty in `--json` mode.

| `exit_code` | `status` | Meaning |
| --- | --- | --- |
| 0 | `ok` | Completed with no error-severity diagnostic |
| 1 | `findings` | At least one error-severity diagnostic (parse, DTS or validation) |
| 2 | `error` (`summary.kind = usage`) | Bad command line; `error` holds the message |
| 4 | `error` (`summary.kind = input`) | Instance file unreadable, or the `conformance` suite root/index unreadable (`summary.kind = conformance-suite`) |

`conformance` specifically exits `0` only when `summary.counts.errored == 0`
(`is_clean` true). `failed` and `unsupported` are decided outcomes: they are
never folded into `passed`, but they do not by themselves make the exit code
nonzero. Read `counts` and `cases[*].status` — one of `passed`, `failed`,
`unsupported`, `errored` — not the exit code alone, and never describe the
counts as conformance to a specification.

Agents must key on `status`/`exit_code` and `diagnostics[*].rule`, never on
prose. `validate` without a DTS returns `xbrl-validate:unsupported` (error), so
a missing validator is never reported as valid. `ok` means "no error findings
from the rules listed in `summary.rules_executed`", not filing validity or
SEC/ESMA conformance.

Each diagnostic: `rule` (stable id, renaming is breaking), `severity`
(`info|warning|error`), `message`, `span` (`{start,end}` half-open byte offsets
or `null`). `diagnostics_truncated` is true when a component dropped findings.

## Captured runs (from `target/debug/xbrl`, fixtures in this repository)

`xbrl --json parse fixtures/instance/basic.xml`

```json
{"schema":"xbrl-sdk/cli-result/v1","command":"parse","status":"ok","exit_code":0,"input":{"path":"fixtures/instance/basic.xml"},"summary":{"schema_refs":1,"contexts":2,"units":2,"facts":4},"diagnostics":[],"diagnostics_truncated":false,"error":null,"output":null}
```

`xbrl --json validate fixtures/instance/basic.xml` (no DTS: fails closed)

```json
{"schema":"xbrl-sdk/cli-result/v1","command":"validate","status":"findings","exit_code":1,"input":{"path":"fixtures/instance/basic.xml"},"summary":{"rules_executed":["structural","references","duplicate-consistency","calculation"],"findings":1,"errors":1,"warnings":0,"info":0,"findings_truncated":false,"dts_entry":null},"diagnostics":[{"rule":"xbrl-validate:unsupported","severity":"error","message":"calculation checks require a DTS; none supplied","span":null}],"diagnostics_truncated":false,"error":null,"output":null}
```

`xbrl --json parse fixtures/instance/invalid-root.xml`

```json
{"schema":"xbrl-sdk/cli-result/v1","command":"parse","status":"findings","exit_code":1,"input":{"path":"fixtures/instance/invalid-root.xml"},"summary":{"kind":"parse"},"diagnostics":[{"rule":"xbrl-instance:invalid-root","severity":"error","message":"expected xbrli:xbrl","span":{"start":39,"end":104}}],"diagnostics_truncated":false,"error":null,"output":null}
```

`xbrl --json validate --input-kind inline fixtures/inline/basic.xhtml --dts
fixtures/taxonomy --entry example.xsd` (authored inline fixture; same core rules,
schema-valid envelope, exit 0)

```json
{"schema":"xbrl-sdk/cli-result/v1","command":"validate","status":"ok","exit_code":0,"input":{"path":"fixtures/inline/basic.xhtml"},"summary":{"rules_executed":["structural","references","duplicate-consistency","calculation","dimensions"],"findings":0,"errors":0,"warnings":0,"info":0,"findings_truncated":false,"dts_entry":"example.xsd"},"diagnostics":[],"diagnostics_truncated":false,"error":null,"output":null}
```

`xbrl --json parse --input-kind inline fixtures/inline/script.xhtml` (hostile
inline fixture fails closed with a typed `xbrl-inline:*` diagnostic)

```json
{"schema":"xbrl-sdk/cli-result/v1","command":"parse","status":"findings","exit_code":1,"input":{"path":"fixtures/inline/script.xhtml"},"summary":{"kind":"parse"},"diagnostics":[{"rule":"xbrl-inline:script-forbidden","severity":"error","message":"script elements are not executed or extracted","span":{"start":401,"end":432}}],"diagnostics_truncated":false,"error":null,"output":null}
```

`xbrl --json conformance --suite fixtures/conformance-smoke` (authored smoke
suite: two inputs are deliberately unusable, so exit 1)

```json
{"schema":"xbrl-sdk/cli-result/v1","command":"conformance","status":"findings","exit_code":1,"input":{"path":"fixtures/conformance-smoke"},"summary":{"suite":"fixtures/conformance-smoke","counts":{"passed":2,"failed":1,"unsupported":1,"errored":2,"total":6,"is_clean":false},"cases":[{"id":"pass.xml#smoke-pass#0","testcase_uri":"pass.xml","testcase":"pass.xml","name":"smoke-pass","instance":"dts/pass-instance.xml","status":"passed","expected":[],"actual":[]},{"id":"fail.xml#smoke-resolved-reference#0","testcase_uri":"fail.xml","testcase":"fail.xml","name":"smoke-resolved-reference","instance":"dts/unresolved-instance.xml","status":"passed","expected":["xbrl:idUnresolved"],"actual":["xbrl-validate:unresolved-reference"]},{"id":"expected-failure.xml#smoke-failed-outcome#0","testcase_uri":"expected-failure.xml","testcase":"expected-failure.xml","name":"smoke-failed-outcome","instance":"dts/pass-instance.xml","status":"failed","expected":["xbrl:idUnresolved"],"actual":[]},{"id":"unsupported.xml#smoke-unsupported#0","testcase_uri":"unsupported.xml","testcase":"unsupported.xml","name":"smoke-unsupported","instance":"dts/pass-instance.xml","status":"unsupported","expected":["xbrldie:PrimaryItemDimensionallyInvalidError"],"actual":["xbrl-conformance:unsupported-error-code"]},{"id":"empty-expectation.xml#smoke-empty-expectation#0","testcase_uri":"empty-expectation.xml","testcase":"empty-expectation.xml","name":"smoke-empty-expectation","instance":null,"status":"errored","expected":[],"actual":["xbrl-conformance:empty-expectation"]},{"id":"errored.xml#smoke-errored#0","testcase_uri":"errored.xml","testcase":"errored.xml","name":"smoke-errored","instance":null,"status":"errored","expected":[],"actual":["xbrl-xml:malformed"]}]},"diagnostics":[{"rule":"xbrl-conformance:errored","severity":"error","message":"case `smoke-empty-expectation` (empty-expectation.xml#smoke-empty-expectation#0) errored (xbrl-conformance:empty-expectation)","span":null},{"rule":"xbrl-conformance:errored","severity":"error","message":"case `smoke-errored` (errored.xml#smoke-errored#0) errored (xbrl-xml:malformed)","span":null}],"diagnostics_truncated":false,"error":null,"output":null}
```

The `diagnostics` array carries one `xbrl-conformance:errored` entry per
errored case (so the envelope is internally consistent when `status` is
`findings`); the underlying rule ids are in the message and in each case's
`actual`.

## Limits and non-goals

Resource limits live in the SDK (`xbrl-xml` `Limits`, DTS limits, validation
limits); the CLI exposes no flag to raise them. Out of scope: AI verdicts, online
services, UI, Arelle/Python runtime, SEC/ESMA certification. Inline XBRL and
Table Linkbase remain out of scope beyond the bounded first slice exposed by
`--input-kind inline`; see `docs/support-matrix.md`. For inline numeric facts the
XBRL value is the displayed value × 10^`scale`; `scale` is limited to -99..=99,
leading-dot decimals are preserved, and out-of-range scales, non-numeric
displayed text, non-QName fact names and formats outside Transformation Registry
1 fail closed with `xbrl-inline:unsupported`. Fact concepts use the namespace
bindings in scope at the fact's own start tag. With a DTS, `render` lays out resolvable axes per `(concept, context)` in an
axes row above the fact's value; a fact whose dimensions cannot be resolved
stays an explicit `[unsupported: dimensional context]` cell with its value
withheld, never a silently dropped or borrowed axis.
Rendering is not a validity verdict: use `validate` for rule findings.
The Rust walkthrough is `cargo run -p xbrl-cli --example sdk_walkthrough`.
