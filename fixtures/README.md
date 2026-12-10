# Test fixtures

Fixtures are **text-first and provenance-labelled**: every fixture directory has
a README (or a header comment inside the file) stating where the data came from,
which specification revision it targets, and what it is expected to prove. No
fixture may be added whose expected result we cannot justify from a cited source
or from a hand-computed derivation.

## Provenance rules

* `authored` — written for this repository from the cited specification text.
* `vendored` — copied from an official test suite or taxonomy package. A
  vendored fixture must record the upstream URL, the upstream revision/date, the
  license and the exact files copied.
* `derived` — computed from another artifact in this repository; record the
  command that produced it.

Third-party corpora are only vendored after a license review; until then a
fixture stays `authored`, and the corresponding conformance claim stays open
(PLAN.md: report unsupported, never fabricated coverage).

## Layout

| Path | Contents |
|---|---|
| `qname/lexical.tsv` | `xbrl-core` qualified-name lexical cases (authored). |
| `instance/basic.xml`, `instance/invalid.tsv` | XBRL 2.1 instance extraction positives and rule-coded negatives (authored; see `instance/README.md`). |
| `render/*` | Text/HTML/CSV goldens for `xbrl-render` (authored scenario and derived smoke; see `render/README.md`). |
| `conformance-smoke/` | Authored mini conformance suite for the `xbrl-conformance` runner: one variation each of passed, failed, unsupported and errored (see `conformance-smoke/README.md`). |
| `inline/` | Authored iXBRL XHTML positives and negatives (script, remote reference, DOCTYPE, depth, size, continuation chain, tuple) for `xbrl-inline` (see `inline/README.md`). |
| `conformance-suites.md` | Provenance rule and record template (URI + SHA-256) for running an external, locally unpacked suite. No external suite is vendored. |

## File format

Tab-separated, `#` comments and blank lines ignored, one case per line:

```
id <TAB> input <TAB> expected_namespace <TAB> expected_local_name <TAB> expected_error_kind
```

`expected_error_kind` is `-` for a case that must parse, otherwise the error
variant the parser must report (snake_case, e.g. `empty_namespace`).
