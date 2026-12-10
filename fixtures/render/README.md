# Render goldens (`xbrl-render`)

Golden outputs compared byte-for-byte by `crates/xbrl-render/tests/`. None of
these is vendored or official conformance data; no conformance claim is made.

Specification basis: XBRL 2.1 REC 2003-12-31 with errata to 2013-02-20
(presentation links §5.2.4, labels §5.2.2, contexts §4.7, units §4.8, accuracy
§4.6); XML 1.0 (Fifth Edition) character escaping; RFC 4180 CSV.

**Unsupported, not valid-by-inference:** with a DTS, `xbrl-render` resolves an
`all` hypercube declared for each fact's own concept and emits an axes row
immediately above that fact's value row (hypercube, dimension, member) in
definition-declaration order then member QName. Explicit members and typed
member values are shown; an unstated explicit dimension shows its declared
default. One concept never borrows another concept's hypercube. A fact whose
aspects do not resolve keeps an explicit `[unsupported: dimensional context]`
cell with its value withheld; a missing fact instead stays `[missing]`.
SEC/ESMA profiles and certification remain unsupported.
Rendering never decides validity.

| File | Provenance | Proves |
|---|---|---|
| `scenario.txt`, `scenario.html`, `scenario.csv` | `authored`: model built in `tests/render.rs::authored_scenario_matches_goldens` from the cited spec text; bytes `derived` by `XBRL_RENDER_BLESS=1 cargo test -p xbrl-render --test render` and then reviewed by hand | value / nil / missing / duplicate / unsupported cells, preferred-label and language selection, nested rows, HTML escaping, CSV quoting and formula defusing, flattened newlines |
| `example.txt`, `example.html`, `example.csv` | `derived` from the authored `fixtures/instance/basic.xml` and `fixtures/taxonomy/example.xsd` (+ linkbases) by `XBRL_RENDER_BLESS=1 cargo test -p xbrl-render --test smoke`, reviewed by hand | local-file smoke: instance + DTS → typed model → all three formats |
| `dimensional-explicit.txt`, `dimensional-explicit.html`, `dimensional-explicit.csv` | `derived` from authored `fixtures/instance/dimensional-render-explicit.xml`, `fixtures/taxonomy/example-dimensions-render.xsd` and `example-dimensions-presentation.xml` by `XBRL_RENDER_BLESS=1 cargo test -p xbrl-render --test smoke`, reviewed by hand | explicit member, inferred default member, explicit axis row and value cells |
| `dimensional-typed.txt`, `dimensional-typed.html`, `dimensional-typed.csv` | `derived` from authored `fixtures/instance/dimensional-render-typed.xml`, `fixtures/taxonomy/example-dimensions-render.xsd` and `example-dimensions-presentation.xml` by `XBRL_RENDER_BLESS=1 cargo test -p xbrl-render --test smoke`, reviewed by hand | typed member value, axis ordering over two dimensions, all three formats |

The CSV goldens use CRLF record terminators (RFC 4180); keep them byte-exact
(`.gitattributes`-style line-ending conversion would break the comparison).

Regenerating: run the command above, inspect `git diff fixtures/render`, and
commit only changes you can justify from the specs.
