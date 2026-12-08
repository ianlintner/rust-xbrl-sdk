//! Data-driven tests for the authored local DTS fixtures.
//!
//! Provenance and spec versions: `fixtures/taxonomy/README.md`.

use std::path::{Path, PathBuf};

use xbrl_core::qname::QName;
use xbrl_taxonomy::dimensions::{ContextElement, DimensionKind, DimensionalRole, HypercubeKind};
use xbrl_taxonomy::dts::{Dts, DtsBuilder, DtsLimits, LinkbaseKind};
use xbrl_taxonomy::rules;

const DIM_NS: &str = "http://example.com/dimensions";

fn dim(local: &str) -> QName {
    QName::new(None, DIM_NS, local).expect("qname")
}

fn dimensions_dts() -> Dts {
    load_subdir(".", "example-dimensions.xsd").expect("dimension fixture DTS")
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/taxonomy")
        .canonicalize()
        .expect("fixture directory")
}

fn load_subdir(subdir: &str, entry: &str) -> Result<Dts, xbrl_core::diagnostic::Diagnostic> {
    let root = fixtures().join(subdir);
    let mut builder = DtsBuilder::new(&root).expect("document root");
    builder.limits(DtsLimits {
        max_documents: 8,
        ..DtsLimits::default()
    });
    builder.discover(entry)
}

#[test]
fn label_arcs_bind_distinct_locator_and_resource_labels() {
    let dts = load_subdir("fixes", "std-label.xsd").expect("conventional label linkbase");
    let ns = "http://example.com/taxonomy";
    let revenue = QName::new(None, ns, "Revenue").expect("qname");
    let assets = QName::new(None, ns, "Assets").expect("qname");
    let labels = dts.labels(&revenue);
    assert_eq!(labels.len(), 1, "{labels:?}");
    assert_eq!(labels[0].text, "Standard revenue");
    // A resource with no incoming concept-label arc must not be attached.
    assert!(dts.labels(&assets).is_empty(), "{:?}", dts.labels(&assets));
}

#[test]
fn discovers_local_dts_deterministically() {
    let dts = load_subdir(".", "example.xsd").expect("valid fixture DTS");
    // xs:include and all three linkbaseRefs are discovered, one document each.
    assert_eq!(dts.documents().len(), 5, "{}", dts.documents().len());
    let mut paths: Vec<_> = dts
        .documents()
        .iter()
        .map(|d| d.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    paths.sort();
    assert_eq!(
        paths,
        vec![
            "example-calculation.xml",
            "example-label.xml",
            "example-presentation.xml",
            "example-types.xsd",
            "example.xsd"
        ]
    );
    // The entry schema is always the first document, in discovery order.
    assert_eq!(
        dts.documents()[0]
            .path
            .file_name()
            .unwrap()
            .to_string_lossy(),
        "example.xsd"
    );
}

#[test]
fn extracts_concepts_and_types_from_schemas() {
    let dts = load_subdir(".", "example.xsd").expect("valid fixture DTS");
    let namespace = "http://example.com/taxonomy";
    assert_eq!(dts.concepts().len(), 4);
    let revenue = dts
        .concept(&QName::new(None, namespace, "Revenue").expect("qname"))
        .expect("Revenue concept");
    assert!(!revenue.is_abstract);
    assert!(revenue.nillable);
    assert_eq!(revenue.period_type.as_deref(), Some("duration"));
    assert_eq!(revenue.type_name.local_name(), "MonetaryType");
    assert_eq!(revenue.id.as_deref(), Some("Revenue"));
    let totals = dts
        .concept(&QName::new(None, namespace, "Totals").expect("qname"))
        .expect("Totals concept");
    assert!(totals.is_abstract);
    assert!(!totals.nillable);
    let types: Vec<_> = dts.types().iter().map(|t| t.name.local_name()).collect();
    assert_eq!(types, vec!["ApprovalType", "MonetaryType"]);
    let monetary = &dts.types()[1];
    assert_eq!(monetary.derivation.as_deref(), Some("extension"));
    assert_eq!(monetary.base.as_deref(), Some("xs:decimal"));
}

#[test]
fn resolves_labels_by_concept_role_and_language() {
    let dts = load_subdir(".", "example.xsd").expect("valid fixture DTS");
    let namespace = "http://example.com/taxonomy";
    let revenue = QName::new(None, namespace, "Revenue").expect("qname");
    let labels = dts.labels(&revenue);
    assert_eq!(labels.len(), 2, "{labels:?}");
    assert_eq!(labels[0].role, "http://www.xbrl.org/2003/role/label");
    assert_eq!(labels[0].text, "Revenue & Sales");
    assert_eq!(labels[0].lang.as_deref(), Some("en"));
    assert_eq!(labels[1].role, "http://www.xbrl.org/2003/role/totalLabel");
    assert_eq!(labels[1].text, "Total revenue");
    assert_eq!(dts.preferred_label(&revenue, None), Some("Revenue & Sales"));
}

#[test]
fn traverses_presentation_graph_deterministically() {
    let dts = load_subdir(".", "example.xsd").expect("valid fixture DTS");
    let namespace = "http://example.com/taxonomy";
    let totals = QName::new(None, namespace, "Totals").expect("qname");
    let roots = dts.presentation_roots();
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].concept, totals);
    let children = dts.presentation_children(&totals);
    assert_eq!(children.len(), 2);
    assert_eq!(children[0].concept.local_name(), "Revenue");
    assert_eq!(children[1].concept.local_name(), "Assets");
    // order is numeric; preferredLabel is preserved for the renderer.
    // Arc metadata has exactly one source of truth: the edge itself.
    assert_eq!(children[0].edge().order, 1.0);
    assert_eq!(
        children[0].edge().preferred_label.as_deref(),
        Some("http://www.xbrl.org/2003/role/totalLabel")
    );
    assert_eq!(
        dts.preferred_label(
            &children[0].concept,
            children[0].edge().preferred_label.as_deref()
        ),
        Some("Total revenue")
    );
}

#[test]
fn traverses_calculation_graph_with_weights() {
    let dts = load_subdir(".", "example.xsd").expect("valid fixture DTS");
    let namespace = "http://example.com/taxonomy";
    let assets = QName::new(None, namespace, "Assets").expect("qname");
    let summands = dts.calculation_summands(&assets);
    assert_eq!(summands.len(), 2);
    // Sorted by numeric order, not by source position (Revenue was written first).
    assert_eq!(summands[0].concept.local_name(), "Expenses");
    assert_eq!(summands[0].edge().weight, -1.0);
    assert_eq!(summands[0].edge().order, 1.0);
    assert_eq!(summands[1].concept.local_name(), "Revenue");
    assert_eq!(summands[1].edge().weight, 1.0);
}

#[test]
fn graph_helpers_have_one_canonical_edge_source() {
    let dts = load_subdir(".", "example.xsd").expect("valid fixture DTS");
    let namespace = "http://example.com/taxonomy";
    let totals = QName::new(None, namespace, "Totals").expect("qname");
    // The presentation helpers are just the generic graph API with the kind
    // fixed; there is no second, kind-parameterised presentation traversal.
    assert_eq!(
        dts.presentation_roots(),
        dts.graph_roots(LinkbaseKind::Presentation)
    );
    let children = dts.presentation_children(&totals);
    assert_eq!(
        children,
        dts.graph_children(LinkbaseKind::Presentation, &totals)
    );
    assert_eq!(children[0].concept, children[0].edge().to);
    assert_eq!(children[0].edge().from, totals);
    assert_eq!(children[0].edge().kind, LinkbaseKind::Presentation);
}

#[test]
fn missing_include_is_a_typed_error() {
    let error = load_subdir("broken", "missing-include.xsd").expect_err("missing include");
    assert_eq!(error.rule().as_str(), rules::REFERENCE_NOT_FOUND);
}

#[test]
fn cyclic_include_terminates_normally() {
    // XML Schema 1.0 §4.2.1: circular include is legal and must terminate.
    let dts = load_subdir("broken", "cycle.xsd").expect("circular include is not an error");
    assert_eq!(dts.documents().len(), 1);
    assert_eq!(dts.concepts().len(), 1);
}

#[test]
fn remote_reference_is_blocked_without_network() {
    let error = load_subdir("broken", "remote.xsd").expect_err("remote blocked");
    assert_eq!(
        error.rule().as_str(),
        xbrl_xml::rules::RESOLVER_REMOTE_BLOCKED
    );
}

#[test]
fn unresolved_locator_is_a_typed_error() {
    let error = load_subdir("broken", "unresolved.xsd").expect_err("unresolved locator");
    assert_eq!(error.rule().as_str(), rules::LOCATOR_UNRESOLVED);
}

#[test]
fn duplicate_ids_are_rejected() {
    let error = load_subdir("broken", "duplicate.xsd").expect_err("duplicate id");
    assert_eq!(error.rule().as_str(), rules::DUPLICATE_ID);
}

#[test]
fn presentation_cycles_are_detected() {
    let error = load_subdir("broken", "presentation-cycle.xsd")
        .expect_err("presentation graph must be acyclic");
    assert_eq!(error.rule().as_str(), rules::GRAPH_CYCLE);
}

#[test]
fn document_limit_is_enforced() {
    let root = fixtures();
    let mut builder = DtsBuilder::new(&root).expect("document root");
    builder.limits(DtsLimits {
        max_documents: 2,
        ..DtsLimits::default()
    });
    let error = builder.discover("example.xsd").expect_err("limit");
    assert_eq!(error.rule().as_str(), rules::LIMIT_DOCUMENTS);
}

#[test]
fn discovery_is_repeatable() {
    let first = load_subdir(".", "example.xsd").expect("first");
    let second = load_subdir(".", "example.xsd").expect("second");
    assert_eq!(first.concepts(), second.concepts());
    assert_eq!(first.documents(), second.documents());
    assert_eq!(
        first.presentation_children(
            &QName::new(None, "http://example.com/taxonomy", "Totals").expect("qname")
        ),
        second.presentation_children(
            &QName::new(None, "http://example.com/taxonomy", "Totals").expect("qname")
        )
    );
}

#[test]
fn ids_are_document_scoped_and_hrefs_name_the_document() {
    // Two schemas reuse ID "Item"; each linkbase target resolves in its own
    // document (XML 1.0 §3.3.1, XBRL 2.1 §3.5.3.7.2).
    let dts = load_subdir("fixes", "scoped-a.xsd").expect("scoped ids");
    let a = QName::new(None, "http://example.com/scoped-a", "Item").expect("qname");
    let b = QName::new(None, "http://example.com/scoped-b", "Item").expect("qname");
    assert_eq!(dts.labels(&a)[0].text, "A item");
    assert_eq!(dts.labels(&b)[0].text, "B item");
}

#[test]
fn locator_by_catalog_mapped_remote_uri_resolves() {
    // OASIS XML Catalogs 1.1 §6.5.5 rewriteURI: extension linkbases normally
    // locate concepts by the remote taxonomy URI, not the mapped local path.
    let root = fixtures().join("fixes");
    let mut builder = DtsBuilder::new(&root).expect("document root");
    builder
        .add_catalog_file("catalog.xml", None)
        .expect("catalog");
    builder.limits(DtsLimits {
        max_documents: 8,
        ..DtsLimits::default()
    });
    let dts = builder.discover("catalog-entry.xsd").expect("catalog DTS");
    let base = QName::new(None, "http://example.com/catalog-base", "Base").expect("qname");
    assert_eq!(dts.documents().len(), 3);
    assert_eq!(dts.labels(&base)[0].text, "Catalog-mapped base");
}

#[test]
fn locator_to_undiscovered_document_is_rejected() {
    let error = load_subdir("broken", "wrong-document-locator.xsd")
        .expect_err("locator to a document outside the DTS");
    assert_eq!(error.rule().as_str(), rules::LOCATOR_UNRESOLVED);
}

#[test]
fn locator_to_non_component_id_is_rejected() {
    let error = load_subdir("broken", "schema-root-locator.xsd")
        .expect_err("schema-root id is not a concept");
    assert_eq!(error.rule().as_str(), rules::LOCATOR_UNRESOLVED);
}

#[test]
fn elrs_are_separate_networks() {
    // Opposite arcs in two ELRs are not a graph cycle (XBRL 2.1 §3.5.3.9.7.3).
    let dts = load_subdir("fixes", "elrs.xsd").expect("separate ELRs");
    let a = QName::new(None, "http://example.com/elrs", "A").expect("qname");
    let b = QName::new(None, "http://example.com/elrs", "B").expect("qname");
    let one = "http://example.com/elr/one";
    let two = "http://example.com/elr/two";
    assert_eq!(dts.presentation_children_in_elr(&a, one).len(), 1);
    assert_eq!(dts.presentation_children_in_elr(&a, two).len(), 0);
    assert_eq!(dts.presentation_children_in_elr(&b, two).len(), 1);
    assert!(dts.relationships().iter().all(|r| !r.elr.is_empty()));
}

#[test]
fn prohibited_and_priority_arcs_are_reported() {
    let error = load_subdir("broken", "prohibited-arc.xsd").expect_err("prohibited arc");
    assert_eq!(error.rule().as_str(), rules::UNSUPPORTED);
    assert!(
        error.message().contains("`use`"),
        "message must name the standard unprefixed attribute: {}",
        error.message()
    );
    let error = load_subdir("broken", "priority-arc.xsd").expect_err("non-default priority");
    assert_eq!(error.rule().as_str(), rules::UNSUPPORTED);
}

#[test]
fn locator_to_named_type_is_rejected() {
    // Presentation arcs must connect concepts (XBRL 2.1 §5.2.4.2).
    let error = load_subdir("broken", "type-locator.xsd").expect_err("type id locator");
    assert_eq!(error.rule().as_str(), rules::LOCATOR_UNRESOLVED);
}

#[test]
fn shared_locator_label_fans_out_to_every_target() {
    let dts = load_subdir("fixes", "shared-locator.xsd").expect("shared locator label");
    let root = QName::new(None, "http://example.com/shared-loc", "Root").expect("qname");
    let mut children: Vec<_> = dts
        .presentation_children(&root)
        .iter()
        .map(|child| child.concept.local_name().to_owned())
        .collect();
    children.sort();
    assert_eq!(children, vec!["B", "C"]);
}

#[test]
fn invalid_decimal_is_rejected() {
    let error = load_subdir("broken", "bad-decimal.xsd").expect_err("NaN order");
    assert_eq!(error.rule().as_str(), rules::INVALID_NUMERIC);
}

#[test]
fn calculation_cycles_are_allowed() {
    // summation-item permits cycles (XBRL 2.1 §5.2.5.2).
    let dts = load_subdir("fixes", "calc-cycle.xsd").expect("calculation cycle");
    assert_eq!(dts.relationships().len(), 2);
}

#[test]
fn a_long_chain_does_not_overflow_the_stack() {
    // Regression for the reviewer's DoS finding: 30,001 concepts and 30,000
    // arcs form a linear chain within the default item budget. The old
    // recursive DFS crashed the process instead of returning a typed result.
    const N: usize = 30_000;
    let dir = std::env::temp_dir().join(format!("xbrl-taxonomy-deep-{}-{}", std::process::id(), N));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let mut schema = String::from(
        "<?xml version=\"1.0\"?>\n<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:link=\"http://www.xbrl.org/2003/linkbase\" \
         xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         targetNamespace=\"http://example.com/deep\" elementFormDefault=\"qualified\">\
         <xs:annotation><xs:appinfo><link:linkbaseRef xlink:type=\"simple\" \
         xlink:href=\"deep.xml\"/></xs:appinfo></xs:annotation>\n",
    );
    for i in 0..=N {
        schema.push_str(&format!(
            "<xs:element name=\"C{i}\" id=\"C{i}\" type=\"xs:decimal\"/>\n"
        ));
    }
    schema.push_str("</xs:schema>\n");
    std::fs::write(dir.join("deep.xsd"), schema).expect("write schema");

    let mut linkbase = String::from(
        "<?xml version=\"1.0\"?>\n<link:linkbase \
         xmlns:link=\"http://www.xbrl.org/2003/linkbase\" \
         xmlns:xlink=\"http://www.w3.org/1999/xlink\">\
         <link:presentationLink xlink:type=\"extended\" \
         xlink:role=\"http://www.xbrl.org/2003/role/presentationLink\">\n",
    );
    for i in 0..=N {
        linkbase.push_str(&format!(
            "<link:loc xlink:type=\"locator\" xlink:href=\"deep.xsd#C{i}\" xlink:label=\"l{i}\"/>\n"
        ));
    }
    for i in 0..N {
        linkbase.push_str(&format!(
            "<link:presentationArc xlink:type=\"arc\" xlink:from=\"l{i}\" xlink:to=\"l{}\" \
             xlink:arcrole=\"http://www.xbrl.org/2003/arcrole/parent-child\" order=\"1\"/>\n",
            i + 1
        ));
    }
    linkbase.push_str("</link:presentationLink></link:linkbase>\n");
    std::fs::write(dir.join("deep.xml"), linkbase).expect("write linkbase");

    let dts = DtsBuilder::new(&dir)
        .expect("document root")
        .discover("deep.xsd")
        .expect("linear chain is valid");
    assert_eq!(dts.concepts().len(), N + 1);
    assert_eq!(dts.relationships().len(), N);
    let root = QName::new(None, "http://example.com/deep", "C0").expect("qname");
    assert_eq!(dts.presentation_children(&root).len(), 1);
    std::fs::remove_dir_all(&dir).expect("cleanup temp dir");
}
// XBRL Dimensions 1.0 cases (authored fixtures under fixtures/taxonomy).

#[test]
fn dimension_substitution_groups_are_recognised() {
    let dts = dimensions_dts();
    let model = dts.dimensions();
    assert_eq!(
        model.typed_domain_ref(&dim("PeriodDimension")),
        Some(&dim("PeriodDomain")),
        "a typedDomainRef is exposed whether or not a hypercube uses it"
    );
    assert!(model.is_hypercube(&dim("RevenueByProduct")));
    assert!(model.is_hypercube(&dim("RevenueBySegment")));
    assert!(model.is_dimension(&dim("ProductDimension")));
    assert!(model.is_dimension(&dim("PeriodDimension")));
    assert_eq!(
        model.role(&dim("ProductDimension")),
        Some(DimensionalRole::Dimension)
    );
    assert_eq!(model.role(&dim("Widgets")), None);
    assert!(!model.is_hypercube(&dim("Widgets")));
}

#[test]
fn definition_arcs_are_retained_as_definition_relationships() {
    let dts = dimensions_dts();
    let definition: Vec<_> = dts
        .relationships()
        .iter()
        .filter(|r| r.kind == LinkbaseKind::Definition)
        .collect();
    assert_eq!(definition.len(), 14, "{definition:#?}");
    // Definition arcs never enter the presentation/calculation graphs; the
    // dimensional model, not a graph walk, is how they are consumed.
    assert!(dts.presentation_roots().is_empty());
    assert!(dts.calculation_summands(&dim("ProductRevenue")).is_empty());
    assert_eq!(
        dts.graph_roots(LinkbaseKind::Definition)
            .iter()
            .map(|root| root.edge().kind)
            .collect::<Vec<_>>(),
        vec![LinkbaseKind::Definition; 3],
        "definition roots: the product, segment and region networks, one per extended link"
    );
}

#[test]
fn all_hypercube_use_is_linked_to_its_primary_item() {
    let dts = dimensions_dts();
    let hypercubes = dts.dimensions().hypercubes_of(&dim("ProductRevenue"));
    assert_eq!(hypercubes.len(), 1);
    let use_ = &hypercubes[0].use_;
    assert_eq!(use_.hypercube, dim("RevenueByProduct"));
    assert_eq!(use_.kind, HypercubeKind::All);
    assert_eq!(use_.elr, "http://example.com/role/revenue");
    assert_eq!(use_.context_element(), ContextElement::Scenario);
    assert_eq!(use_.context_element.as_str(), "scenario");
    assert_eq!(use_.closed, Some(true));
    assert!(use_.is_closed());
}

#[test]
fn not_all_hypercube_use_takes_the_primary_item_from_the_target() {
    let dts = dimensions_dts();
    let hypercubes = dts.dimensions().hypercubes_of(&dim("SegmentRevenue"));
    assert_eq!(hypercubes.len(), 1);
    let use_ = &hypercubes[0].use_;
    assert_eq!(use_.hypercube, dim("RevenueBySegment"));
    assert_eq!(use_.kind, HypercubeKind::NotAll);
    assert_eq!(use_.context_element(), ContextElement::Segment);
    assert_eq!(use_.closed, None);
    assert!(!use_.is_closed());
    assert!(
        dts.dimensions()
            .hypercubes_of(&dim("RevenueBySegment"))
            .is_empty(),
        "the notAll hypercube is not itself a primary item"
    );
}

#[test]
fn hypercube_dimension_arcs_expose_dimensions_in_arc_order() {
    let dts = dimensions_dts();
    let hypercubes = dts.dimensions().hypercubes_of(&dim("ProductRevenue"));
    let dimensions = &hypercubes[0].dimensions;
    let names: Vec<_> = dimensions
        .iter()
        .map(|dimension| dimension.concept.local_name())
        .collect();
    assert_eq!(names, vec!["ProductDimension", "PeriodDimension"]);
    assert!(dimensions[0].is_usable());
    assert!(dimensions[0].typed_domain_ref().is_none());
    assert_eq!(
        dts.dimensions()
            .dimensions_of(&dim("RevenueByProduct"), "http://example.com/role/revenue")
            .len(),
        2
    );
}

#[test]
fn explicit_dimension_walks_domain_members_with_usable_and_default() {
    let dts = dimensions_dts();
    let hypercubes = dts.dimensions().hypercubes_of(&dim("ProductRevenue"));
    let product = &hypercubes[0].dimensions[0];
    assert_eq!(product.kind, DimensionKind::Explicit);
    assert_eq!(product.domains.len(), 1);
    let domain = &product.domains[0];
    assert_eq!(domain.head, dim("AllProducts"));
    assert_eq!(domain.target_role, "http://example.com/role/revenue");
    assert_eq!(product.default_member(), Some(&dim("AllProducts")));
    let default = product.default.as_ref().expect("a declared default");
    assert_eq!(default.member, dim("AllProducts"));
    let members: Vec<_> = domain
        .members
        .iter()
        .map(|member| {
            (
                member.concept.local_name(),
                member.depth,
                member.is_usable(),
            )
        })
        .collect();
    assert_eq!(
        members,
        vec![
            ("Widgets", 1, false),
            ("Gadgets", 1, true),
            ("East", 2, false)
        ],
        "{:#?}",
        domain.members
    );
    assert_eq!(domain.members[0].usable, Some(false));
    assert_eq!(domain.members[1].usable, None);
    assert_eq!(
        domain.members[1].path,
        vec![dim("AllProducts"), dim("Gadgets")]
    );
    assert_eq!(domain.members[2].usable, Some(false));
    assert_eq!(
        domain.members[2].path,
        vec![dim("AllProducts"), dim("Gadgets"), dim("East")],
        "usable=false on the nested arc is honoured"
    );
}

#[test]
fn target_role_reads_members_from_another_extended_link() {
    let dts = dimensions_dts();
    let hypercubes = dts.dimensions().hypercubes_of(&dim("SegmentRevenue"));
    let region = &hypercubes[0].dimensions[0];
    assert_eq!(region.concept, dim("RegionDimension"));
    // The notAll arc's targetRole moves the hypercube-dimension arcs out of
    // `revenue` into `segment-hypercube`.
    assert_eq!(region.elr, "http://example.com/role/segment-hypercube");
    assert_eq!(
        region.target_role.as_deref(),
        Some("http://example.com/role/region-domain")
    );
    assert!(!region.is_usable(), "usable=\"false\" is honoured");
    assert_eq!(region.usable, Some(false));
    // The hypercube-dimension arc's targetRole moves the dimension-domain
    // lookup out of `segment-hypercube` into `region-domain`, where the head
    // and its members are declared.
    assert_eq!(region.domains.len(), 1);
    let domain = &region.domains[0];
    assert_eq!(domain.head, dim("AllRegions"));
    assert_eq!(domain.target_role, "http://example.com/role/region-domain");
    assert_eq!(
        region.default_member(),
        Some(&dim("North")),
        "a default declared in a separate ELR belongs to the dimension"
    );
    let names: Vec<_> = domain
        .members
        .iter()
        .map(|member| member.concept.local_name())
        .collect();
    assert_eq!(names, vec!["North", "South"]);
    assert!(domain.members.iter().all(|member| member.is_usable()));
}

#[test]
fn typed_dimension_resolves_its_typed_domain_ref() {
    let dts = dimensions_dts();
    let hypercubes = dts.dimensions().hypercubes_of(&dim("ProductRevenue"));
    let period = &hypercubes[0].dimensions[1];
    assert_eq!(period.concept, dim("PeriodDimension"));
    assert!(
        period.domains.is_empty(),
        "typed dimensions have no domains"
    );
    match &period.kind {
        DimensionKind::Typed { typed_domain_ref } => {
            assert_eq!(typed_domain_ref, &dim("PeriodDomain"));
        }
        other => panic!("expected a typed dimension, got {other:?}"),
    }
    assert_eq!(period.typed_domain_ref(), Some(&dim("PeriodDomain")));
}

#[test]
fn dimension_model_is_deterministic() {
    let first = dimensions_dts();
    let second = dimensions_dts();
    assert_eq!(first, second);
    assert_eq!(first.dimensions(), second.dimensions());
}

#[test]
fn multiple_default_members_are_rejected() {
    let error = load_subdir("broken", "dimension-multiple-default.xsd")
        .expect_err("two default members for one dimension");
    assert_eq!(error.rule().as_str(), rules::MULTIPLE_DIMENSION_DEFAULT);
}

#[test]
fn dimension_default_on_typed_dimension_is_rejected() {
    let error = load_subdir("broken", "dimension-default-typed.xsd")
        .expect_err("typed dimension cannot have a default");
    assert_eq!(error.rule().as_str(), rules::DIMENSION_DEFAULT_ON_TYPED);
}

#[test]
fn missing_typed_domain_ref_target_is_rejected() {
    let error = load_subdir("broken", "dimension-typed-domain.xsd")
        .expect_err("typedDomainRef names no element");
    assert_eq!(error.rule().as_str(), rules::TYPED_DOMAIN_REF_UNRESOLVED);
}

#[test]
fn domain_member_cycles_are_rejected() {
    let error = load_subdir("broken", "dimension-cycle.xsd").expect_err("domain-member cycle");
    assert_eq!(error.rule().as_str(), rules::DIMENSION_CYCLE);
}

#[test]
fn non_xdt_definition_arcroles_are_unsupported() {
    let error = load_subdir("broken", "dimension-unsupported-arcrole.xsd")
        .expect_err("essence-alias is not an XDT arcrole");
    assert_eq!(error.rule().as_str(), rules::UNSUPPORTED);
}

#[test]
fn hypercube_dimension_target_role_moves_the_dimension_domain_lookup() {
    // The dimension-domain arc sits in the hypercube-dimension arc's own
    // extended link while its targetRole names another role: Dimensions 1.0
    // §2.1.4 looks the domain up in the target role, so the arc is orphaned.
    let error = load_subdir("broken", "dimension-domain-in-source-elr.xsd")
        .expect_err("a dimension-domain arc outside the targetRole network is orphaned");
    assert_eq!(error.rule().as_str(), rules::UNSUPPORTED, "{error:?}");
}

#[test]
fn target_role_on_a_domain_member_arc_is_unsupported() {
    // A `targetRole` below a domain member redirects the member tree's lower
    // levels; this loader does not follow it, so it must fail closed.
    let error = load_subdir("broken", "dimension-domain-member-target-role.xsd")
        .expect_err("targetRole on a domain-member arc is unsupported");
    assert_eq!(error.rule().as_str(), rules::UNSUPPORTED, "{error:?}");
}

#[test]
fn xbrldt_arc_attributes_are_read_by_namespace() {
    // Dimensions 1.0 defines closed, contextElement, usable and targetRole as
    // global xbrldt attributes. The fixture writes them with the xbrldt prefix;
    // an unprefixed attribute with the same name must be ignored.
    let dts = dimensions_dts();
    let product = dts
        .relationships()
        .iter()
        .find(|r| {
            r.arcrole == "http://xbrl.org/int/dim/arcrole/all" && r.from == dim("ProductRevenue")
        })
        .expect("the all arc");
    assert_eq!(product.context_element.as_deref(), Some("scenario"));
    assert_eq!(product.closed, Some(true));
    let region = dts
        .relationships()
        .iter()
        .find(|r| {
            r.arcrole == "http://xbrl.org/int/dim/arcrole/hypercube-dimension"
                && r.to == dim("RegionDimension")
        })
        .expect("the region hypercube-dimension arc");
    assert_eq!(region.usable, Some(false));
    assert_eq!(
        region.target_role.as_deref(),
        Some("http://example.com/role/region-domain")
    );
}

#[test]
fn nested_domain_members_inherit_usable_false() {
    let dts = dimensions_dts();
    let product = &dts.dimensions().hypercubes_of(&dim("ProductRevenue"))[0].dimensions[0];
    let east = product.domains[0]
        .members
        .iter()
        .find(|member| member.concept == dim("East"))
        .expect("East is nested under Gadgets");
    assert_eq!(east.usable, Some(false));
    assert!(!east.is_usable());
}

#[test]
fn default_declared_in_a_separate_elr_belongs_to_the_dimension() {
    let dts = dimensions_dts();
    let segment = &dts.dimensions().hypercubes_of(&dim("SegmentRevenue"))[0];
    let region = &segment.dimensions[0];
    let default = region.default.as_ref().expect("RegionDimension default");
    assert_eq!(default.member, dim("North"));
    assert_eq!(default.elr, "http://example.com/role/region-default");
    // The default does not add a domain: it is the target of the arc.
    assert_eq!(region.domains.len(), 1);
    assert_eq!(region.domains[0].head, dim("AllRegions"));
}

#[test]
fn missing_or_invalid_context_element_is_rejected() {
    let entry = "dimension-missing-context.xsd";
    let error = load_subdir("broken", entry).expect_err(entry);
    assert_eq!(
        error.rule().as_str(),
        rules::HYPERCUBE_MISSING_CONTEXT_ELEMENT,
        "{entry}: {error:?}"
    );
}

#[test]
fn default_member_outside_the_domain_is_rejected() {
    let error = load_subdir("broken", "dimension-default-not-member.xsd")
        .expect_err("MemberA is not in DomainA");
    assert_eq!(error.rule().as_str(), rules::DIMENSION_DEFAULT_NOT_MEMBER);
}

#[test]
fn hypercube_endpoint_must_be_a_hypercube_item() {
    let error = load_subdir("broken", "dimension-not-a-hypercube.xsd")
        .expect_err("NotAHypercube is not a hypercubeItem");
    assert_eq!(error.rule().as_str(), rules::INVALID_STRUCTURE);
}

#[test]
fn default_repeated_in_several_elrs_is_collapsed() {
    // Dimensions 1.0 limits the default *member* per dimension, not the number
    // of arcs: extension taxonomies repeat the same default arc in each
    // statement ELR. The duplicate must be accepted and collapse to one
    // default. `domain-member` children of the default member declared in a
    // separate extended link are not part of the domain tree (XBRL 2.1
    // §3.5.3.9.7.3) but must not be reported as orphaned either.
    let dts = load_subdir(".", "example-repeated-default.xsd").expect("repeated-default DTS");
    let item = QName::new(None, "http://example.com/dimensions/repeated", "Item").expect("qname");
    let hypercubes = dts.dimensions().hypercubes_of(&item);
    assert_eq!(hypercubes.len(), 1);
    let region = &hypercubes[0].dimensions[0];
    let default = region.default.as_ref().expect("RegionDimension default");
    let all_regions =
        QName::new(None, "http://example.com/dimensions/repeated", "AllRegions").expect("qname");
    assert_eq!(default.member, all_regions);
    assert_eq!(
        region.domains.len(),
        1,
        "a default is never a second domain"
    );
    assert_eq!(region.domains[0].head, all_regions);
    let names: Vec<&str> = region.domains[0]
        .members
        .iter()
        .map(|member| member.concept.local_name())
        .collect();
    assert_eq!(names, vec!["North", "South"]);
    assert!(
        region.domains[0]
            .members
            .iter()
            .all(|member| member.is_usable())
    );
}

#[test]
fn dangling_hypercube_dimension_target_role_is_rejected() {
    // A `targetRole` naming no definition extended link cannot be followed;
    // the dimension must not silently come out with zero domains.
    let error = load_subdir("broken", "dimension-dangling-target-role.xsd")
        .expect_err("a dangling targetRole is unsupported");
    assert_eq!(error.rule().as_str(), rules::UNSUPPORTED, "{error:?}");
}

#[test]
fn every_typed_dimension_rule_is_registered() {
    let all: Vec<&str> = rules::ALL.to_vec();
    for rule in [
        rules::HYPERCUBE_MISSING_CONTEXT_ELEMENT,
        rules::DIMENSION_DEFAULT_NOT_MEMBER,
        rules::MULTIPLE_DIMENSION_DEFAULT,
        rules::DIMENSION_DEFAULT_ON_TYPED,
        rules::DIMENSION_CYCLE,
        rules::TYPED_DOMAIN_REF_UNRESOLVED,
    ] {
        assert!(all.contains(&rule), "{rule} is not registered");
    }
}
