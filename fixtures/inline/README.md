# Inline XBRL fixtures (authored)

All files in this directory are **authored** for this repository. No official
iXBRL conformance suite or third-party report has been copied, and no file here
is evidence of conformance to any specification. The authored source is the
[Inline XBRL 1.0 REC 2010-04-20 with corrected errata 2011-08-17](https://www.xbrl.org/specification/inlinexbrl-part1/rec-2010-04-20/inlinexbrl-part1-rec-2010-04-20+corrected-errata-2011-08-17.html),
sections 2–5, together with the XBRL 2.1 REC and `crates/xbrl-xml/src/limits.rs`
for the shared limits. Every file carries its own provenance comment.

The XBRL 1.0 inline namespace `http://www.xbrl.org/2013/inlineXBRL` is used
(the 1.1 REC keeps this URI). Inline 1.1 target documents, IXDS sets and HTML5
(non-XML) documents are explicitly out of scope for this slice.

| File | Proves | Expected |
| --- | --- | --- |
| `basic.xhtml` | One schemaRef, two contexts, one unit, two `ix:nonFraction` facts (with `scale`, `format`, `sign`) and one `ix:nonNumeric` with `ix:continuation` concatenation | Success: 1 schema ref, 2 contexts, 1 unit, 3 facts. `123,000` with `ixt:numcommadot`, `scale="3"` extracts as `123000000` (displayed × 10^scale). |
| `script.xhtml` | `<script>` element | `xbrl-inline:script-forbidden`, fail closed |
| `remote.xhtml` | Remote `xlink:href` and `img/@src` | `xbrl-inline:remote-reference`, fail closed |
| `doctype.xhtml` | DOCTYPE and entity declaration | `xbrl-inline:doctype-forbidden`, fail closed |
| `deep.xhtml` | 300 nested `<div>`s vs. the shared default depth limit of 256 | `xbrl-inline:limit-depth`, fail closed |
| `oversize.xhtml` | ~70 KiB document vs. a 1 KiB budget set by the test | `xbrl-inline:limit-document-size`, fail closed |
| `continuation-missing.xhtml` | `continuedAt` names no existing `ix:continuation` | `xbrl-inline:continuation-broken`, fail closed |
| `continuation-cycle.xhtml` | Two continuations reference each other | `xbrl-inline:continuation-cycle`, fail closed |
| `tuple.xhtml` | `ix:tuple`, a documented non-goal | `xbrl-inline:unsupported`, fail closed |
| `inner-namespaces.xhtml` | Prefixes declared on `ix:references`, `ix:resources`, `<p>` and a fact | Success: 1 schema ref, 1 context, 1 unit, 1 fact with value `1234` |
| `injected-name.xhtml` | Entity-encoded `@name` that decodes to injected instance markup | `xbrl-inline:unsupported`, fail closed |
| `scale-out-of-range.xhtml` | `scale="300000000"` | `xbrl-inline:unsupported`, fail closed without unbounded allocation |
| `non-numeric.xhtml` | Displayed text that is not a decimal number | `xbrl-inline:unsupported`, fail closed |

Regression tests for these fixtures and for URI scheme variants (`http:`, `data:`, `javascript:`) live in `crates/xbrl-inline/tests/review_fixes.rs`; namespace-scope, leading-dot and transformation-format cases live in `crates/xbrl-inline/tests/namespace_scope.rs`.

`deep.xhtml` and `oversize.xhtml` were generated from the spec-derived rules
above by a local script; no external data was used.
