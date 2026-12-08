# Dimensional fixtures: one file per rule id

Authored for this repository from XBRL Dimensions 1.0 Recommendation
2012-01-25 (with errata through 2012-01-25), §2.1–2.4, against the authored
taxonomy `fixtures/taxonomy/example-dimensions.xsd` (entry
`example.xsd`). Nothing is copied from an official suite and no conformance
pass is claimed.

| File | Expected finding(s) | Clause |
|---|---|---|
| `dimensional-valid.xml` | none | §2.1 explicit/typed members, §2.2.1 default not stated, §2.3/§2.4 combinations |
| `dimensional-invalid-undeclared.xml` | `xbrl-validate:dimension-undeclared` | §2.1: `AllRegions` is a domain, not a `xbrldt:dimensionItem` |
| `dimensional-invalid-member.xml` | `xbrl-validate:dimension-member-invalid` | §2.1.1: `Widgets` is in the domain but `domain-member` marks it `usable="false"` |
| `dimensional-invalid-typed.xml` | `xbrl-validate:dimension-typed-member-invalid` | §2.1.2: the typed member element is not `PeriodDomain` |
| `dimensional-invalid-default.xml` | `xbrl-validate:dimension-default-stated` | §2.2.1: `AllProducts` is ProductDimension's default member |
| `dimensional-invalid-hypercube.xml` | `xbrl-validate:dimension-hypercube-invalid` | §2.3: an `all` hypercube dimension (PeriodDimension) is not stated |

`crates/xbrl-validate/tests/dimensions.rs` also builds in-memory variants of
these documents for the remaining positive/negative pairs (closed hypercube,
`contextElement` placement, `notAll` combinations) so every rule id has both a
positive and a negative case without duplicating near-identical files.

Parser negatives (malformed members, `xbrl-instance:invalid-dimension`) live as
rows in `invalid.tsv`, read by `crates/xbrl-xml/tests/instance.rs`.
