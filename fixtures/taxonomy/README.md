# Local DTS / linkbase fixtures

Provenance: **authored** for this repository from XBRL 2.1 Recommendation
2003-12-31 with errata through 2013-02-20 (§3 namespaces, §4.3 schema
references, §5 linkbases, §6 labels, §7 presentation/calculation), XML Schema
1.0 Part 1 (2nd ed., 2004-10-28) §3.2–3.4, XLink 1.0 (2001-06-27), XML Base
(2001-06-27) and RFC 3986 (2005-01). No content is vendored. Each file carries
its own authored provenance comment.

| Path | Proves |
|---|---|
| `example.xsd`, `example-types.xsd` | Deterministic local DTS discovery through `xs:include` and `link:linkbaseRef`; concept and type extraction; element identity by expanded name; abstract/nillable/periodType metadata. |
| `example-label.xml` | Label linkbase: `link:loc` → `xlink:href` id resolution, `label` resources by role and `xml:lang`, `labelArc` traversal. |
| `example-presentation.xml` | Presentation linkbase: `parent-child` arcs, `order`, `preferredLabel` and deterministic child ordering. |
| `example-calculation.xml` | Calculation linkbase: `summation-item` arcs, `order`, `weight`. |
| `fixes/std-label.xsd`, `fixes/std-label.xml` | Conventional distinct xlink labels (`loc_revenue` → `labelArc` → `lab_revenue`); orphan resource gets no label; XBRL 2.1 §5.2.2.3. |
| `fixes/scoped-*.xsd`, `fixes/scoped-*-label.xml` | XML IDs are document-scoped; the same `id="Item"` in two schemas resolves to different concepts; href document part is honoured. |
| `fixes/elrs.xsd`, `fixes/elrs.xml` | Opposite arcs in two extended-link roles are separate networks, not a graph cycle. |
| `fixes/calc-cycle.xsd`, `fixes/calc-cycle.xml` | `summation-item` cycles are allowed (XBRL 2.1 §5.2.5.2). |
| `broken/missing-include.xsd` | Missing local schema reference is a rule-coded error, not an empty DTS. |
| `broken/cycle.xsd` | Circular `xs:include` is legal and terminates via the visited set (XML Schema 1.0 §4.2.1). |
| `broken/unresolved.xsd`, `broken/unresolved.xml` | A locator pointing at a nonexistent id is reported with its rule id. |
| `broken/remote.xsd` | Remote `xs:import` is blocked without any network I/O. |
| `broken/duplicate.xsd` | Duplicate `xs:element` id in one schema is rejected. |
| `broken/presentation-cycle.xsd`, `broken/presentation-cycle.xml` | Cyclic presentation `parent-child` arcs within one ELR are detected. |
| `broken/wrong-document-locator.*` | A locator naming an existing id in an undiscovered document fails closed. |
| `broken/schema-root-locator.*` | An id on `xs:schema` is not a concept; locators to it fail closed. |
| `broken/prohibited-arc.*`, `broken/priority-arc.*` | Unsupported arc `use`/`priority` are reported instead of silently becoming relationships. `use` uses the standard unprefixed form from XBRL 2.1 §3.5.3.9.7.4 / xl-2003-12-31.xsd. |
| `broken/type-locator.*` | A locator to a named `xs:simpleType` id is not a concept and fails closed (XBRL 2.1 §5.2.4.2). |
| `fixes/shared-locator.*` | An xlink label shared by two locators fans out to both relationship targets in document order (XLink 1.0 §5.1.3). |
| `fixes/catalog.xml`, `fixes/catalog-entry.xsd`, `fixes/tax/base.xsd`, `fixes/catalog-label.xml` | OASIS XML Catalogs 1.1 §6.5.5: locator hrefs naming a catalog-mapped remote schema resolve to the discovered local document. |
| `broken/bad-decimal.xml`, `broken/bad-decimal.xsd` | Non-decimal `order` (`NaN`) is rejected (XML Schema 1.0 §3.2.3). |
| `example-dimensions.xsd`, `example-definition.xml` | XBRL Dimensions 1.0 §2–3 (authored): `xbrldt:hypercubeItem`/`xbrldt:dimensionItem` substitution groups and `xbrldt:typedDomainRef`; `all` with `xbrldt:closed` and `xbrldt:contextElement="scenario"`, `notAll` with `xbrldt:contextElement="segment"`; `hypercube-dimension` with `xbrldt:usable="false"` and `xbrldt:targetRole`; `dimension-domain`, `dimension-default`, `domain-member` with `xbrldt:usable="false"` (including a nested member); a typed dimension; `xbrldt:targetRole` on all three arc kinds that redirect a lookup (`notAll` → where its `hypercube-dimension` arcs live, `hypercube-dimension` → where the `dimension-domain` arc lives, which in turn names the extended link holding the `domain-member` arcs), each hop in a separate extended link; a default member declared in its own extended link and not used as a second domain head. All four arc attributes are written in the xbrldt namespace (`xbrldt-2005.xsd` global attributes). |
| `example-dimensions-render.xsd`, `example-dimensions-presentation.xml` | Rendering-only authored entry: `xs:include` of the dimensional schema plus a presentation linkbase over `ProductRevenue`/`SegmentRevenue` (XBRL 2.1 §5.2.4), so dimensional rendering can walk a network without changing the validation fixture's expectation of no presentation roots. |
| `broken/dimension-missing-context.*` | An `all` arc without `xbrldt:contextElement`, which is mandatory (Dimensions 1.0 §3.1.2): `xbrl-taxonomy:hypercube-missing-context-element`. |
| `example-dimensions-nonstring.xsd`, `example-nonstring-definition.xml` | Dimensions 1.0 §2.5.2 (authored): a typed domain with non-string XML Schema type (`xs:date`) so an empty typed value cannot be passed without type validation. |
| `broken/dimension-default-not-member.*` | A `dimension-default` whose target is not in the dimension's domain (Dimensions 1.0 §2.2.1): `xbrl-taxonomy:dimension-default-not-member`. |
| `broken/dimension-not-a-hypercube.*` | The target of an `all` arc does not substitute for `xbrldt:hypercubeItem`: `xbrl-taxonomy:invalid-structure`. |
| `broken/dimension-multiple-default.*` | Two different default members for one explicit dimension (any extended link): `xbrl-taxonomy:multiple-dimension-default` (Dimensions 1.0 §3.2.4). |
| `broken/dimension-default-typed.*` | `dimension-default` naming a typed dimension: `xbrl-taxonomy:dimension-default-on-typed`. |
| `broken/dimension-typed-domain.*` | `xbrldt:typedDomainRef` with no element declaration behind its fragment: `xbrl-taxonomy:typed-domain-ref-unresolved`. |
| `broken/dimension-cycle.*` | `domain-member` graph cycle: `xbrl-taxonomy:dimension-cycle` (Dimensions 1.0 §3.2.3). |
| `broken/dimension-unsupported-arcrole.*` | A definition arcrole that is not a Dimensions 1.0 arcrole (`essence-alias`) is `UNSUPPORTED`, never dropped. |
| `broken/dimension-domain-member-target-role.*` | `xbrldt:targetRole` on a `domain-member` arc: the redirect is not modelled, so it is `xbrl-taxonomy:unsupported` rather than ignored. |
| `broken/dimension-domain-in-source-elr.*` | A `dimension-domain` arc left in the `hypercube-dimension` arc's own extended link while its `xbrldt:targetRole` names another role: the domain lookup follows the target role (Dimensions 1.0 §2.1.4), so the arc is orphaned and `xbrl-taxonomy:unsupported`. |
| `example-repeated-default.xsd`, `example-repeated-default.xml` | XBRL Dimensions 1.0 §3.2.4 (authored): the same `dimension-default` arc from one explicit dimension to one member is repeated in three extended link roles and collapses to a single default; a `domain-member` child of the default member declared in a separate extended link is not orphaned (XBRL 2.1 §3.5.3.9.7.3) but is not part of the domain tree either. |
| `broken/dimension-dangling-target-role.*` | The `hypercube-dimension` arc's `xbrldt:targetRole` names an extended link role no definition link uses: the redirected lookup cannot be followed, so it fails closed with `xbrl-taxonomy:unsupported` instead of reporting a domain-less dimension (Dimensions 1.0 §2.1.4). |

Relationship equivalence and priority-based arc override are not implemented;
non-default priority and `use="prohibited"` fail closed with `UNSUPPORTED`
(XBRL 2.1 §3.5.3.9.7.4).

XBRL Dimensions: the dimensional fixtures are authored from XBRL Dimensions
1.0 Recommendation 2012-01-25 with errata through 2012-01-25 (§2 element
declarations, §3 definition linkbase arcroles). Only the extension taxonomy is
interpreted: base-taxonomy hypercubes are never loaded or unioned. Definition
arcs outside the six Dimensions 1.0 arcroles fail closed with `UNSUPPORTED`.

Official conformance material (not copied; no pass/fail claim): the XBRL
2025-07-16 conformance archive at
<https://www.xbrl.org/2025/XBRL-CONF-2025-07-16.zip>. Relevant case families:
`Common/200-linkbase`, `Common/210-label`, `Common/220-presentation`,
`Common/230-calculation`, `Common/300-schema`. No license grant was established
for vendoring, so this fixture set stays authored and does not assert official
conformance.
