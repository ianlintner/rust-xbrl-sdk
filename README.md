# Rust XBRL SDK

A pure-Rust, headless XBRL SDK and toolchain for parsing, validating, and
rendering XBRL reports. **Status: bounded XBRL 2.1 instance reading, DTS
discovery, core validation, headless rendering, a local CLI and a first slice
of Inline XBRL extraction are implemented; the SDK is not conforming or
certified.** See [PLAN.md](PLAN.md) for phased
scope and verifiable milestones, [docs/support-matrix.md](docs/support-matrix.md)
for the exact supported/unsupported matrix, and
[docs/mvp-integration.md](docs/mvp-integration.md) for end-to-end smoke evidence.

The first release targets XBRL 2.1 instances, common taxonomies/linkbases, core
diagnostics, headless rendering, and a CLI. Dimensions and a first, bounded
Inline XBRL slice are implemented; OIM, Formula, regulatory profiles and the
rest of Inline XBRL are later milestones. Unsupported standards
must be reported as unsupported, not silently accepted.

Standards index: https://specifications.xbrl.org/ . No UI or Python/Arelle runtime in the SDK. License: MIT.

## Repository layout

The workspace (`rust-toolchain.toml` pins the exact toolchain and components) has seven crates with one-directional dependency edges; the contract is written down in [docs/architecture.md](docs/architecture.md).

| Crate | Responsibility | Baseline state |
|---|---|---|
| `xbrl-core` | Typed model: qualified names, instance facts/contexts/units, diagnostics | Implemented (syntax subset; no DTS validation) |
| `xbrl-xml` | Bounded, namespace-aware XBRL 2.1 XML reading/extraction | Implemented (supported subset; no conformance claim) |
| `xbrl-taxonomy` | DTS resolution, schemas, concepts, linkbases | Implemented (local-only; common linkbases) |
| `xbrl-inline` | Inline XBRL (iXBRL) extraction | Partial (first slice; no conformance claim) |
| `xbrl-validate` | Core rule engine and profiles | Implemented (4 rule families; fail-closed gaps) |
| `xbrl-render` | Headless text/HTML/CSV rendering | Implemented (SDK formats; no filing renderer) |
| `xbrl-cli` | `xbrl` binary: `parse`, `validate`, `render`, `--json` | Implemented (versioned JSON envelope) |

`xbrl-core` and `xbrl-xml` provide the supported instance syntax subset;
`xbrl-taxonomy`, `xbrl-validate`, `xbrl-render`, `xbrl-inline` and
`xbrl-cli` provide the implemented
slices documented in [docs/support-matrix.md](docs/support-matrix.md). The
inline slice is partial and no official iXBRL suite has been run. The `parse`, `validate` and
`render` subcommands run real local operations; `validate` without a DTS emits
`xbrl-validate:unsupported` and unknown subcommands are usage errors, so no
unimplemented path can print an empty success.

## Commands

Run from the repository root; they are the same commands CI (`.github/workflows/ci.yml`) runs.

```sh
cargo fmt --all -- --check                                    # formatting
cargo clippy --workspace --all-targets -- -D warnings         # lints (warnings are errors)
cargo test --locked --workspace                                # unit, integration and doc tests
cargo test --locked --workspace --doc                          # doc tests only
cargo bench --locked --workspace --no-run                      # build the criterion harness
cargo run -q -p xbrl-cli -- --json parse fixtures/instance/basic.xml  # CLI smoke
```

`--locked` matches CI. End-to-end CLI smoke and recorded results are in
[docs/mvp-integration.md](docs/mvp-integration.md); the first criterion baseline
is in [docs/benchmark-baseline.md](docs/benchmark-baseline.md). CI only builds
benchmarks; the recorded numbers come from an explicit local `cargo bench` run
with the exact command and toolchain documented there.

## Using the `xbrl` CLI

The `xbrl` binary is installed as the `xbrl` crate (`crates/xbrl-cli`). Run it
from the repository root with `cargo run -q -p xbrl-cli -- ...`; every command
below was run for real against the committed fixtures. `--json` is a global
flag and may appear before or after the subcommand.

Exit codes (see `crates/xbrl-cli/src/lib.rs` `ExitStatus` and
`crates/xbrl-cli/tests/cli.rs`):

| Code | Meaning |
| ---: | --- |
| 0 | command completed with no error-severity finding |
| 1 | command ran but produced an error-severity finding (e.g. invalid instance, or `validate:unsupported`) |
| 2 | usage error: unrecognized command or bad flags/arguments |
| 4 | input error: the instance could not be read |

### parse

`xbrl parse <INSTANCE>` prints a typed-model summary.

```sh
cargo run -q -p xbrl-cli -- parse fixtures/instance/basic.xml
```

stdout, exit 0:

```text
parsed fixtures/instance/basic.xml
schemaRefs: 1
contexts: 2
units: 2
facts: 4
```

### validate

`xbrl validate <INSTANCE> [--dts <DIR> --entry <REF>]` runs the rule engine.
Without `--dts`/`--entry` the validator fails closed with an
`xbrl-validate:unsupported` finding instead of claiming a clean report.

```sh
cargo run -q -p xbrl-cli -- validate fixtures/instance/basic.xml \
  --dts fixtures/taxonomy --entry example.xsd
```

stdout, exit 0:

```text
validated fixtures/instance/basic.xml: 0 finding(s) (0 error(s), 0 warning(s), 0 info), rules: structural, references, duplicate-consistency, calculation
```

Without `--dts`, exit 1 (finding, rules still execute):

```text
$ cargo run -q -p xbrl-cli -- validate fixtures/instance/basic.xml
validated fixtures/instance/basic.xml: 1 finding(s) (1 error(s), 0 warning(s), 0 info), rules: structural, references, duplicate-consistency, calculation
error [xbrl-validate:unsupported] calculation checks require a DTS; none supplied
```

### render

`xbrl render <INSTANCE> --dts <DIR> --entry <REF> [--format text|html|csv]`
builds a presentation report (default format: `text`). The `text` report for
the fixture above is:

```sh
cargo run -q -p xbrl-cli -- render fixtures/instance/basic.xml \
  --dts fixtures/taxonomy --entry example.xsd --format text
```

stdout, exit 0:

```text
ELR: http://www.xbrl.org/2003/role/presentationLink
Label                               | Concept                              | c2 2025-01-01 to 2025-12-31
------------------------------------+--------------------------------------+-----------------------------
{http://example.com/taxonomy}Totals | {http://example.com/taxonomy}Totals  |
  Total revenue                     | {http://example.com/taxonomy}Revenue | 123000 iso:USD [decimals=-3]
  Assets                            | {http://example.com/taxonomy}Assets  | [missing]
```

`--format html` prints a self-contained document (excerpt, elided lines marked `...`):

```sh
cargo run -q -p xbrl-cli -- render fixtures/instance/basic.xml \
  --dts fixtures/taxonomy --entry example.xsd --format html
```

stdout, exit 0:

```html
<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<title>XBRL presentation report</title>
...
<tr class="depth-1"><th scope="row" class="text">Total revenue</th><td class="text">{http://example.com/taxonomy}Revenue</td><td class="value">123000 iso:USD [decimals=-3]</td></tr>
<tr class="depth-1"><th scope="row" class="text">Assets</th><td class="text">{http://example.com/taxonomy}Assets</td><td class="missing">[missing]</td></tr>
...
</html>
```

`--format csv` (RFC 4180, CRLF line endings) prints:

```sh
cargo run -q -p xbrl-cli -- render fixtures/instance/basic.xml \
  --dts fixtures/taxonomy --entry example.xsd --format csv
```

stdout, exit 0 (rows shown without their CRLF terminators):

```text
Depth,Label,Concept,c2 2025-01-01 to 2025-12-31
0,{http://example.com/taxonomy}Totals,{http://example.com/taxonomy}Totals,
1,Total revenue,{http://example.com/taxonomy}Revenue,123000 iso:USD [decimals=-3]
1,Assets,{http://example.com/taxonomy}Assets,[missing]
```

### conformance

`xbrl conformance --suite <DIR>` runs a local, already-unpacked conformance-suite
style testcase directory (`testcases.xml` listing testcase documents) through
`xbrl-conformance` and prints one row per variation. Nothing is downloaded; the
only suite in this repository is the authored smoke suite, which is **not** a
conformance test of any specification.

```sh
cargo run -q -p xbrl-cli -- conformance --suite fixtures/conformance-smoke
```

stdout, exit 1 (`errored` is nonzero because two inputs are deliberately broken):

```text
suite fixtures/conformance-smoke: 6 case(s) — passed 2, failed 1, unsupported 1, errored 2, is_clean false
status       case                                             expected                                      actual                                 
-----------  -----------------------------------------------  --------------------------------------------  ---------------------------------------
passed       pass.xml#smoke-pass#0                                                                                                                 
passed       fail.xml#smoke-resolved-reference#0              xbrl:idUnresolved                             xbrl-validate:unresolved-reference     
failed       expected-failure.xml#smoke-failed-outcome#0      xbrl:idUnresolved                                                                    
unsupported  unsupported.xml#smoke-unsupported#0              xbrldie:PrimaryItemDimensionallyInvalidError  xbrl-conformance:unsupported-error-code
errored      empty-expectation.xml#smoke-empty-expectation#0                                                xbrl-conformance:empty-expectation     
errored      errored.xml#smoke-errored#0                                                                    xbrl-xml:malformed                     
```

(each errored case also gets one `error [xbrl-conformance:errored]` line on
stderr; the suite itself is the authored fixture, not an official corpus.)

Exit code is **0 only when no case errored**; `failed` and `unsupported` are
decided outcomes — reported, never folded into `passed` — but do not by
themselves change the exit code. Under `--json` the payload is
`summary.counts` (`passed`, `failed`, `unsupported`, `errored`, `total`,
`is_clean`) plus `summary.cases[]`; see `docs/agent-tool-contract.md` for a
captured run.

### Inline XBRL input

`parse`, `validate` and `render` accept `--input-kind inline` to read an iXBRL
XHTML document instead of an XBRL 2.1 XML instance. The extraction is a bounded
first slice: `ix:nonNumeric` (with continuations), `ix:nonFraction` (supported
`format`/`scale`/`sign` subset), hidden contexts, units and schemaRefs. For
`ix:nonFraction` the XBRL value is the displayed number × 10^`scale` (Inline
XBRL 1.0 §2.1); `scale` is bounded to -99..=99, displayed text must be a plain
unsigned decimal (leading-dot forms such as `.5` are preserved), and
`sign="-"` negates it. Supported `format` values are the default,
`ixt:no-determined-pattern`, `ixt:numcomma` (comma decimal separator) and
`ixt:numcommadot` (comma grouping, dot decimal), resolved against Transformation
Registry 1 by namespace URI. Fact names must be valid QNames resolved against
the bindings in scope at the fact's own start tag, so sibling prefix rebinding
cannot change an earlier fact's concept. Scripts,
remote references, DOCTYPE/entities, broken continuations and unsupported
constructs fail closed with `xbrl-inline:*` diagnostics. No network access and
no HTML5 (non-XML) parsing. See [fixtures/inline/README.md](fixtures/inline/README.md)
for the authored fixtures and `docs/support-matrix.md` for exact limits.

```sh
cargo run -q -p xbrl-cli -- --json validate --input-kind inline \
  fixtures/inline/basic.xhtml --dts fixtures/taxonomy --entry example.xsd
```

`--input-kind xml` is the default and leaves existing commands unchanged.

### --json

`--json` emits the versioned result envelope published in
`docs/cli-result.schema.json` (`xbrl-sdk/cli-result/v1`): one line on stdout,
nothing on stderr, with `status`, `exit_code`, `input`, `summary`,
`diagnostics` and `error` fields.

```sh
cargo run -q -p xbrl-cli -- --json parse fixtures/instance/basic.xml
```

stdout, exit 0:

```json
{"schema":"xbrl-sdk/cli-result/v1","command":"parse","status":"ok","exit_code":0,"input":{"path":"fixtures/instance/basic.xml"},"summary":{"schema_refs":1,"contexts":2,"units":2,"facts":4},"diagnostics":[],"diagnostics_truncated":false,"error":null,"output":null}
```

### Failure modes

An invalid instance is a normal finding, not a crash (exit 1):

```sh
cargo run -q -p xbrl-cli -- parse fixtures/instance/invalid-root.xml
```

stderr, exit 1:

```text
error [xbrl-instance:invalid-root] expected xbrli:xbrl (bytes 39..104)
```

An unreadable file is an input error (exit 4):

```sh
cargo run -q -p xbrl-cli -- parse fixtures/instance/does-not-exist.xml
```

stderr, exit 4:

```text
error: cannot read instance `fixtures/instance/does-not-exist.xml`: No such file or directory (os error 2)
```

No arguments is a usage error (exit 2): stdout is empty and stderr starts with
the message `error: missing command; see xbrl --help` followed by the usage text
(the actual message includes backticks around `xbrl --help`).

## Tests and fixtures

Behavior lives in unit tests inside each crate, in integration tests under `crates/*/tests/`, and in data-driven fixtures under [fixtures/](fixtures/) (provenance rules and file format: [fixtures/README.md](fixtures/README.md)). Fixture-driven tests assert a specific failure *kind*, not merely "an error occurred".
