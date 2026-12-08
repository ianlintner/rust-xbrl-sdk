//! Discovery of the XBRL Dimensions 1.0 model from definition linkbases.
//!
//! Split from [`crate::dts`] so both files stay readable; the entry point is
//! [`build_dimensions`], called once per DTS after every document, concept,
//! XML ID and relationship is known.
//!
//! # `xbrldt:targetRole` (Dimensions 1.0 §2.1.4)
//!
//! A `targetRole` attribute redirects the arcs *below* the arc that carries it
//! into the extended link role it names:
//!
//! * on an `all`/`notAll` arc it is the role searched for the
//!   `hypercube-dimension` arcs of that hypercube use;
//! * on a `hypercube-dimension` arc it is the role searched for the
//!   `dimension-domain` arcs of that dimension;
//! * on a `dimension-domain` arc it is the role searched for the
//!   `domain-member` arcs below the domain head.
//!
//! This module implements all three. Definition arcs that cannot be attached
//! to the model — a `targetRole` on a `domain-member` or `dimension-default`
//! arc, a `targetRole` naming no definition extended link, or a definition arc
//! with a non-XDT arcrole — fail closed with [`crate::rules::UNSUPPORTED`]
//! rather than being dropped.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use xbrl_core::diagnostic::Diagnostic;
use xbrl_core::qname::QName;
use xbrl_xml::uri::Uri;

use crate::dimensions::{
    self, ContextElement, DefaultMember, Dimension, DimensionKind, DimensionModel, DimensionalRole,
    Domain, DomainMember, Hypercube, HypercubeKind, HypercubeUse,
};
use crate::dts::{ParsedDocument, RawTypedDomain, arc_error, check_limit, diagnostic, empty_span};
use crate::model::{Concept, LinkbaseKind, Relationship};
use crate::rules;

type ArcIndex = usize;

/// One hypercube use being merged: `(extended link role, hypercube, primary
/// item, the arcs asserting it)`.
type MergedUse<'a> = (String, String, String, Vec<(ArcIndex, &'a Relationship)>);

/// One definition extended link role and every dimensional arc it holds.
struct Network<'a> {
    elr: String,
    /// `all` / `notAll` arcs, grouped by hypercube concept.
    primary: BTreeMap<String, Vec<(ArcIndex, &'a Relationship)>>,
    /// `hypercube-dimension` arcs, grouped by hypercube concept.
    hypercube_dimension: BTreeMap<String, Vec<(ArcIndex, &'a Relationship)>>,
    /// `dimension-domain` arcs, grouped by dimension concept.
    dimension_domain: BTreeMap<String, Vec<(ArcIndex, &'a Relationship)>>,
    /// `domain-member` arcs, grouped by domain/member source concept.
    domain_member: BTreeMap<String, Vec<(ArcIndex, &'a Relationship)>>,
}

impl<'a> Network<'a> {
    fn new(elr: String) -> Self {
        Self {
            elr,
            primary: BTreeMap::new(),
            hypercube_dimension: BTreeMap::new(),
            dimension_domain: BTreeMap::new(),
            domain_member: BTreeMap::new(),
        }
    }
}

pub(crate) struct BuildInput<'a> {
    pub(crate) parsed: &'a [(String, ParsedDocument)],
    pub(crate) concepts: &'a [Concept],
    pub(crate) concept_index: &'a HashMap<String, usize>,
    pub(crate) ids: &'a HashMap<(PathBuf, String), Option<QName>>,
    pub(crate) alias_paths: &'a HashMap<String, PathBuf>,
    pub(crate) aliases: &'a HashMap<PathBuf, HashSet<String>>,
    pub(crate) relationships: &'a [Relationship],
    pub(crate) max_items: usize,
}

pub(crate) fn build_dimensions(input: &BuildInput<'_>) -> Result<DimensionModel, Diagnostic> {
    let BuildInput {
        parsed,
        concepts,
        concept_index,
        ids,
        alias_paths,
        aliases,
        relationships,
        max_items,
    } = *input;
    // 1. Dimensional roles. A concept is a hypercube or a dimension when its
    // substitution group names xbrldt:hypercubeItem / xbrldt:dimensionItem
    // (Dimensions 1.0 §2.1); every arc endpoint is cross-checked against that
    // declaration below.
    let mut roles: BTreeMap<String, DimensionalRole> = BTreeMap::new();
    for concept in concepts {
        let local = concept
            .substitution_group
            .as_ref()
            .filter(|group| group.namespace() == dimensions::XBRLDT_NS)
            .map(QName::local_name);
        let role = match local {
            Some("hypercubeItem") => Some(DimensionalRole::Hypercube),
            Some("dimensionItem") => Some(DimensionalRole::Dimension),
            _ => None,
        };
        if let Some(role) = role {
            roles.insert(concept.name.to_clark(), role);
        }
    }
    // `xbrldt:typedDomainRef` is only meaningful on a `dimensionItem` and only
    // names an element declaration of a discovered schema; anything else fails
    // closed rather than producing a half-typed dimension.
    let mut typed_domain_refs: BTreeMap<String, QName> = BTreeMap::new();
    for (_uri, parsed) in parsed {
        let ParsedDocument::Schema(schema) = parsed else {
            continue;
        };
        for declaration in &schema.typed_domains {
            let declaration = resolve_typed_domain(
                declaration,
                &roles,
                concept_index,
                ids,
                alias_paths,
                aliases,
                &schema.element_ids,
            )?;
            typed_domain_refs
                .entry(declaration.concept.to_clark())
                .or_insert_with(|| declaration.typed_domain_ref.clone());
        }
    }

    // 2. Index the dimensional arcs by extended link role, preserving
    // document order. Arc roles are checked against the declared role of each
    // endpoint as they are read. `dimension-default` arcs are indexed DTS-wide
    // as well: a default belongs to its dimension wherever it is declared.
    let mut networks: BTreeMap<String, Network<'_>> = BTreeMap::new();
    let mut defaults: BTreeMap<String, Vec<(ArcIndex, &Relationship)>> = BTreeMap::new();
    for (index, arc) in relationships
        .iter()
        .enumerate()
        .filter(|(_, arc)| arc.kind == LinkbaseKind::Definition)
    {
        let network = networks
            .entry(arc.elr.clone())
            .or_insert_with(|| Network::new(arc.elr.clone()));
        match arc.arcrole.as_str() {
            dimensions::ALL => {
                require_role(
                    &roles,
                    concept_index,
                    &arc.to,
                    DimensionalRole::Hypercube,
                    arc,
                )?;
                network
                    .primary
                    .entry(arc.to.to_clark())
                    .or_default()
                    .push((index, arc));
            }
            dimensions::NOT_ALL => {
                require_role(
                    &roles,
                    concept_index,
                    &arc.from,
                    DimensionalRole::Hypercube,
                    arc,
                )?;
                network
                    .primary
                    .entry(arc.from.to_clark())
                    .or_default()
                    .push((index, arc));
            }
            dimensions::HYPERCUBE_DIMENSION => {
                require_role(
                    &roles,
                    concept_index,
                    &arc.from,
                    DimensionalRole::Hypercube,
                    arc,
                )?;
                require_role(
                    &roles,
                    concept_index,
                    &arc.to,
                    DimensionalRole::Dimension,
                    arc,
                )?;
                network
                    .hypercube_dimension
                    .entry(arc.from.to_clark())
                    .or_default()
                    .push((index, arc));
            }
            dimensions::DIMENSION_DOMAIN => {
                require_role(
                    &roles,
                    concept_index,
                    &arc.from,
                    DimensionalRole::Dimension,
                    arc,
                )?;
                network
                    .dimension_domain
                    .entry(arc.from.to_clark())
                    .or_default()
                    .push((index, arc));
            }
            dimensions::DIMENSION_DEFAULT => {
                require_role(
                    &roles,
                    concept_index,
                    &arc.from,
                    DimensionalRole::Dimension,
                    arc,
                )?;
                defaults
                    .entry(arc.from.to_clark())
                    .or_default()
                    .push((index, arc));
            }
            dimensions::DOMAIN_MEMBER => {
                // A `targetRole` on a `domain-member` arc would redirect the
                // arcs below that member; this loader does not follow it, and
                // ignoring it would silently truncate the member tree.
                if let Some(role) = &arc.target_role {
                    return Err(arc_error(
                        rules::UNSUPPORTED,
                        format!(
                            "xbrldt:targetRole {role:?} on a domain-member arc is not supported"
                        ),
                        arc.span.unwrap_or_else(empty_span),
                    ));
                }
                network
                    .domain_member
                    .entry(arc.from.to_clark())
                    .or_default()
                    .push((index, arc));
            }
            other => {
                return Err(arc_error(
                    rules::UNSUPPORTED,
                    format!("definition arcrole {other:?} is not an XBRL Dimensions 1.0 arcrole"),
                    arc.span.unwrap_or_else(empty_span),
                ));
            }
        }
    }

    // 3. Default members belong to the dimension, not to a domain or an ELR:
    // at most one default member per dimension across the whole DTS
    // (Dimensions 1.0 §3.2.4; errata xbrldte:TooManyDefaultMembersError). The
    // constraint is on the default *member*, so repeating the same
    // `dimension-default` arc in several extended link roles — usual in
    // filer extension taxonomies — is allowed and collapsed here; two different
    // members are an error. A dangling `targetRole` is rejected: it cannot be
    // followed and dropping it silently would half-read the construct.
    let mut default_members: BTreeMap<String, DefaultMember> = BTreeMap::new();
    for (dimension, arcs) in &defaults {
        if typed_domain_refs.contains_key(dimension) {
            return Err(arc_error(
                rules::DIMENSION_DEFAULT_ON_TYPED,
                format!("dimension-default names the typed dimension {dimension}"),
                arcs[0].1.span.unwrap_or_else(empty_span),
            ));
        }
        for (_, arc) in arcs {
            if let Some(role) = arc.target_role.as_deref() {
                if role != arc.elr {
                    return Err(arc_error(
                        rules::UNSUPPORTED,
                        format!(
                            "dimension-default arc from {dimension} uses xbrldt:targetRole \
                             {role:?}, which is not modelled; the default member is the arc \
                             target"
                        ),
                        arc.span.unwrap_or_else(empty_span),
                    ));
                }
            }
        }
        let (_, first) = arcs[0];
        let mut conflict: Option<&Relationship> = None;
        for (_, arc) in arcs {
            if arc.to != first.to {
                conflict = Some(arc);
                break;
            }
        }
        if let Some(other) = conflict {
            let span = other.span.unwrap_or_else(empty_span);
            return Err(arc_error(
                rules::MULTIPLE_DIMENSION_DEFAULT,
                format!(
                    "{dimension} has more than one dimension-default member ({} and {}); a \
                     dimension has at most one default member across the DTS",
                    first.to.to_clark(),
                    other.to.to_clark()
                ),
                span,
            ));
        }
        let (_, arc) = arcs[0];
        default_members.insert(
            dimension.clone(),
            DefaultMember {
                member: arc.to.clone(),
                elr: arc.elr.clone(),
            },
        );
    }

    // 4. Typed dimensions are their declared domain element; a typed dimension
    // cannot also carry domain-member data.
    for dimension in typed_domain_refs.keys() {
        for network in networks.values() {
            if let Some(arcs) = network.dimension_domain.get(dimension) {
                return Err(arc_error(
                    rules::DIMENSION_DEFAULT_ON_TYPED,
                    format!("typed dimension {dimension} also declares dimension-domain arcs"),
                    arcs[0].1.span.unwrap_or_else(empty_span),
                ));
            }
        }
    }

    let mut counts = Counts {
        total: 0,
        max: max_items,
    };

    // 5. One hypercube use per (ELR, hypercube, primary item): the arcs of one
    // network that assert the same use are merged. The first arc defines the
    // `targetRole` (if any) of the use; every arc asserting the same use must
    // agree on it.
    let mut merged: Vec<MergedUse<'_>> = Vec::new();
    for network in networks.values() {
        for (hypercube, arcs) in &network.primary {
            for (index, arc) in arcs {
                let primary_item = match arc.arcrole.as_str() {
                    dimensions::ALL => &arc.from,
                    _ => &arc.to,
                };
                if !concept_index.contains_key(&primary_item.to_clark()) {
                    return Err(arc_error(
                        rules::ARC_UNRESOLVED,
                        format!(
                            "primary item {} of a {:?} arc is not a concept of this DTS",
                            primary_item.to_clark(),
                            arc.arcrole
                        ),
                        arc.span.unwrap_or_else(empty_span),
                    ));
                }
                let key = (
                    network.elr.clone(),
                    hypercube.clone(),
                    primary_item.to_clark(),
                );
                match merged.iter_mut().find(|entry| {
                    (entry.0.as_str(), entry.1.as_str(), entry.2.as_str())
                        == (key.0.as_str(), key.1.as_str(), key.2.as_str())
                }) {
                    Some(entry) => entry.3.push((*index, *arc)),
                    None => merged.push((key.0, key.1, key.2, vec![(*index, *arc)])),
                }
            }
        }
    }

    let mut hypercubes: Vec<Hypercube> = Vec::new();
    for (elr, hypercube_key, primary_key, arcs) in merged {
        let use_ = hypercube_use(&arcs)?;
        let (primary_of_use, cube) = (&use_.primary_item.to_clark(), &use_.hypercube.to_clark());
        if primary_of_use != &primary_key || cube != &hypercube_key {
            return Err(arc_error(
                rules::INVALID_STRUCTURE,
                "all/notAll arcs disagree on which element is the primary item or the hypercube",
                arcs[0].1.span.unwrap_or_else(empty_span),
            ));
        }
        // `targetRole` on the all/notAll arc names the network holding the
        // `hypercube-dimension` arcs of this use (Dimensions 1.0 §2.1.4).
        let hypercube_role = arcs[0].1.target_role.as_deref().unwrap_or(elr.as_str());
        for (_, arc) in &arcs {
            if arc.target_role.as_deref().unwrap_or(elr.as_str()) != hypercube_role {
                return Err(arc_error(
                    rules::INVALID_STRUCTURE,
                    format!(
                        "all/notAll arcs of the same hypercube use disagree on xbrldt:targetRole \
                         ({hypercube_role:?})"
                    ),
                    arc.span.unwrap_or_else(empty_span),
                ));
            }
        }
        if !networks.contains_key(hypercube_role) {
            return Err(arc_error(
                rules::UNSUPPORTED,
                format!(
                    "xbrldt:targetRole {hypercube_role:?} of a hypercube use has no definition \
                     extended link in this DTS"
                ),
                arcs[0].1.span.unwrap_or_else(empty_span),
            ));
        }
        let mut dimensions: Vec<Dimension> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for (_, arc) in networks[hypercube_role]
            .hypercube_dimension
            .get(&hypercube_key)
            .into_iter()
            .flatten()
        {
            if !seen.insert(arc.to.to_clark()) {
                continue;
            }
            counts.bump()?;
            dimensions.push(resolve_dimension(
                arc,
                &networks,
                &typed_domain_refs,
                &mut counts,
            )?);
        }
        hypercubes.push(Hypercube { use_, dimensions });
    }

    // 6. Attach the default member to every use of its dimension and check it
    // is a member of that dimension's domain tree (Dimensions 1.0 §2.2.1).
    // A default is a member, never a second domain head.
    for hypercube in &mut hypercubes {
        for dimension in &mut hypercube.dimensions {
            dimension.default = default_members.get(&dimension.concept.to_clark()).cloned();
        }
    }
    let mut checked: HashSet<String> = HashSet::new();
    for hypercube in &hypercubes {
        for dimension in &hypercube.dimensions {
            let Some(default) = &dimension.default else {
                continue;
            };
            if !checked.insert(dimension.concept.to_clark()) {
                continue;
            }
            let is_member = hypercubes.iter().any(|other| {
                other.dimensions.iter().any(|use_| {
                    use_.concept == dimension.concept
                        && use_.domains.iter().any(|domain| {
                            domain.head == default.member
                                || domain
                                    .members
                                    .iter()
                                    .any(|member| member.concept == default.member)
                        })
                })
            });
            if !is_member {
                let span = defaults
                    .get(&dimension.concept.to_clark())
                    .and_then(|arcs| arcs.first())
                    .and_then(|(_, arc)| arc.span)
                    .or(hypercube.use_.span);
                return Err(diagnostic(
                    rules::DIMENSION_DEFAULT_NOT_MEMBER,
                    format!(
                        "default member {} of {} is not a member of its domain",
                        default.member.to_clark(),
                        dimension.concept.to_clark()
                    ),
                    span,
                ));
            }
        }
    }

    // 7. Every definition arc must be reachable from a hypercube use: a
    // `dimension-domain` arc must belong to an ELR some `hypercube-dimension`
    // arc names (its own or through `targetRole`), and a `domain-member` arc
    // must be below a domain head walked from a dimension. Anything else is a
    // construct this loader does not model, and fails closed.
    let anchored: HashSet<&str> = networks
        .values()
        .flat_map(|network| network.hypercube_dimension.values().flatten())
        .map(|(_, arc)| arc.target_role.as_deref().unwrap_or(arc.elr.as_str()))
        .collect();
    for network in networks.values() {
        for arcs in network.dimension_domain.values() {
            let (_, arc) = arcs[0];
            if !anchored.contains(network.elr.as_str()) {
                return Err(arc_error(
                    rules::UNSUPPORTED,
                    format!(
                        "dimension-domain arc from {} in ELR {} is not reachable from any \
                         hypercube-dimension arc",
                        arc.from.to_clark(),
                        network.elr
                    ),
                    arc.span.unwrap_or_else(empty_span),
                ));
            }
        }
    }
    // Every (ELR, parent) pair reachable below a walked domain head, plus the
    // members of every walked path: a `domain-member` arc is modelled when its
    // parent node is reachable in the arc's own ELR, or when its parent is an
    // ancestor of a walked path. Children of a walked member declared in a
    // separate extended link are not part of the domain tree (XBRL 2.1
    // §3.5.3.9.7.3), but they are attached to a modelled member, so they are
    // not orphans either.
    let mut reachable: HashSet<(String, String)> = HashSet::new();
    for hypercube in &hypercubes {
        for dimension in &hypercube.dimensions {
            for domain in &dimension.domains {
                collect_reachable(&domain.head, &domain.target_role, &networks, &mut reachable);
                for member in &domain.members {
                    for pair in member.path.windows(2) {
                        reachable.insert((domain.target_role.clone(), pair[0].to_clark()));
                    }
                    for network in networks.values() {
                        for (_, arc) in network
                            .domain_member
                            .get(&member.concept.to_clark())
                            .into_iter()
                            .flatten()
                        {
                            reachable.insert((arc.elr.clone(), arc.from.to_clark()));
                        }
                    }
                }
            }
        }
    }
    for network in networks.values() {
        for arcs in network.domain_member.values() {
            for (_, arc) in arcs {
                let elr = arc.elr.clone();
                let from = arc.from.to_clark();
                if !reachable.contains(&(elr, from)) {
                    return Err(arc_error(
                        rules::UNSUPPORTED,
                        format!(
                            "domain-member arc {} -> {} in ELR {} is not reachable from any \
                             dimension",
                            arc.from.to_clark(),
                            arc.to.to_clark(),
                            arc.elr
                        ),
                        arc.span.unwrap_or_else(empty_span),
                    ));
                }
            }
        }
    }

    hypercubes.sort_by(|a, b| {
        (
            &a.use_.elr,
            &a.use_.primary_item.to_clark(),
            &a.use_.hypercube.to_clark(),
        )
            .cmp(&(
                &b.use_.elr,
                &b.use_.primary_item.to_clark(),
                &b.use_.hypercube.to_clark(),
            ))
    });
    Ok(DimensionModel::new(roles, typed_domain_refs, hypercubes))
}

/// Confirms that an arc endpoint declares the dimensional role the arcrole
/// requires, and that the endpoint exists in the DTS.
fn require_role(
    roles: &BTreeMap<String, DimensionalRole>,
    concept_index: &HashMap<String, usize>,
    concept: &QName,
    expected: DimensionalRole,
    arc: &Relationship,
) -> Result<(), Diagnostic> {
    if !concept_index.contains_key(&concept.to_clark()) {
        return Err(arc_error(
            rules::ARC_UNRESOLVED,
            format!(
                "{} of a {:?} arc is not a concept of this DTS",
                concept.to_clark(),
                arc.arcrole
            ),
            arc.span.unwrap_or_else(empty_span),
        ));
    }
    match roles.get(&concept.to_clark()) {
        Some(role) if *role == expected => Ok(()),
        _ => Err(diagnostic(
            rules::INVALID_STRUCTURE,
            format!(
                "{} is used as a {:?} by a {:?} arc but does not declare that substitution group",
                concept.to_clark(),
                expected,
                arc.arcrole
            ),
            arc.span,
        )),
    }
}

/// A resolved `xbrldt:typedDomainRef`: the declaring dimension and the element
/// declaration its fragment resolves to.
struct TypedDomainResolved {
    concept: QName,
    typed_domain_ref: QName,
}

/// One `xbrldt:typedDomainRef`: it must sit on an `xbrldt:dimensionItem` and
/// the fragment must name an element declaration of a discovered schema of the
/// DTS, never an undiscovered document, a type or the schema root
/// (Dimensions 1.0 §2.1).
fn resolve_typed_domain(
    declaration: &RawTypedDomain,
    roles: &BTreeMap<String, DimensionalRole>,
    concept_index: &HashMap<String, usize>,
    ids: &HashMap<(PathBuf, String), Option<QName>>,
    alias_paths: &HashMap<String, PathBuf>,
    aliases: &HashMap<PathBuf, HashSet<String>>,
    element_ids: &HashMap<String, Option<QName>>,
) -> Result<TypedDomainResolved, Diagnostic> {
    let concept_key = declaration.concept.to_clark();
    if roles.get(&concept_key) != Some(&DimensionalRole::Dimension)
        || !concept_index.contains_key(&concept_key)
    {
        return Err(diagnostic(
            rules::INVALID_STRUCTURE,
            format!(
                "xbrldt:typedDomainRef is declared on {concept_key}, which is not an xbrldt:dimensionItem"
            ),
            Some(declaration.span),
        ));
    }
    let target = Uri::parse(&declaration.reference)
        .and_then(|reference| declaration.base.resolve(&reference))
        .map_err(|error| {
            diagnostic(
                rules::INVALID_STRUCTURE,
                error.message().to_owned(),
                Some(declaration.span),
            )
        })?;
    let document = target.without_fragment().to_string();
    let in_dts = alias_paths.contains_key(&document)
        && aliases
            .get(&alias_paths[&document])
            .is_some_and(|names| names.contains(&document));
    let resolved = in_dts
        .then(|| target.fragment())
        .flatten()
        .and_then(|fragment| {
            let path = &alias_paths[&document];
            if element_ids.contains_key(fragment) {
                // The element id is shared with `ids`, which holds the
                // resolved concept name (or `None` for a non-concept target).
                ids.get(&(path.clone(), fragment.to_owned()))
                    .cloned()
                    .flatten()
            } else {
                None
            }
        })
        .ok_or_else(|| {
            arc_error(
                rules::TYPED_DOMAIN_REF_UNRESOLVED,
                format!(
                    "xbrldt:typedDomainRef {:?} does not name an element declaration in a \
                     discovered schema",
                    declaration.reference
                ),
                declaration.span,
            )
        })?;
    Ok(TypedDomainResolved {
        concept: declaration.concept.clone(),
        typed_domain_ref: resolved,
    })
}

/// The `all` / `notAll` arcs of one merged hypercube use: same kind, same
/// `xbrldt:contextElement`, and the same `xbrldt:closed` when any arc carries
/// one. The primary item is the `all` arc's source and the `notAll` arc's
/// target (Dimensions 1.0 §3.1.2, §3.1.3); `xbrldt:contextElement` is
/// mandatory on both.
fn hypercube_use(arcs: &[(ArcIndex, &Relationship)]) -> Result<HypercubeUse, Diagnostic> {
    let first = arcs[0].1;
    let kind = match first.arcrole.as_str() {
        dimensions::ALL => HypercubeKind::All,
        _ => HypercubeKind::NotAll,
    };
    let context_element = first
        .context_element
        .as_deref()
        .and_then(ContextElement::parse)
        .ok_or_else(|| {
            arc_error(
                rules::HYPERCUBE_MISSING_CONTEXT_ELEMENT,
                format!(
                    "a {:?} arc requires an xbrldt:contextElement of segment or scenario, got {:?}",
                    first.arcrole, first.context_element
                ),
                first.span.unwrap_or_else(empty_span),
            )
        })?;
    for (_, arc) in arcs {
        let same_kind = arc.arcrole == first.arcrole;
        let same_context = arc.context_element == first.context_element;
        let same_closed =
            !(arc.closed.is_some() || first.closed.is_some()) || arc.closed == first.closed;
        if !(same_kind && same_context && same_closed) {
            return Err(arc_error(
                rules::INVALID_STRUCTURE,
                format!(
                    "conflicting {:?} arcs assert one hypercube use with different kind, \
                     xbrldt:contextElement or xbrldt:closed",
                    first.arcrole
                ),
                arc.span.unwrap_or_else(empty_span),
            ));
        }
    }
    let (primary_item, hypercube) = if kind == HypercubeKind::All {
        (&first.from, &first.to)
    } else {
        (&first.to, &first.from)
    };
    Ok(HypercubeUse {
        primary_item: primary_item.clone(),
        elr: first.elr.clone(),
        hypercube: hypercube.clone(),
        kind,
        context_element,
        closed: first.closed,
        span: first.span,
    })
}

/// Tracks the dimensional item budget so a pathological domain walk cannot
/// exceed `max_items`.
struct Counts {
    total: usize,
    max: usize,
}

impl Counts {
    fn bump(&mut self) -> Result<(), Diagnostic> {
        self.total += 1;
        check_limit(self.total, self.max)
    }
}

/// Resolves one `hypercube-dimension` arc into a [`Dimension`]. The explicit
/// dimension's domain heads come from `dimension-domain` arcs in the network
/// named by the `hypercube-dimension` arc's `xbrldt:targetRole`, else in the
/// arc's own extended link; the head's member tree is walked in the
/// `dimension-domain` arc's `xbrldt:targetRole`, else in that same network
/// (Dimensions 1.0 §2.1.4). Typed dimensions carry their declared domain
/// element and no domains.
fn resolve_dimension(
    arc: &Relationship,
    networks: &BTreeMap<String, Network<'_>>,
    typed_domain_refs: &BTreeMap<String, QName>,
    counts: &mut Counts,
) -> Result<Dimension, Diagnostic> {
    let concept_key = arc.to.to_clark();
    if let Some(typed_domain_ref) = typed_domain_refs.get(&concept_key) {
        return Ok(Dimension {
            concept: arc.to.clone(),
            elr: arc.elr.clone(),
            usable: arc.usable,
            target_role: arc.target_role.clone(),
            kind: DimensionKind::Typed {
                typed_domain_ref: typed_domain_ref.clone(),
            },
            domains: Vec::new(),
            default: None,
        });
    }
    // The `hypercube-dimension` `targetRole` moves the dimension-domain lookup
    // into the named network; an absent role keeps it in the arc's own extended
    // link. A role naming no definition extended link is rejected — the arcs it
    // should have redirected to cannot be read, and treating the dimension as
    // domain-less would half-read the DTS (the all/notAll case fails closed too).
    let domain_role = arc.target_role.as_deref().unwrap_or(arc.elr.as_str());
    let domain_network = networks.get(domain_role).ok_or_else(|| {
        arc_error(
            rules::UNSUPPORTED,
            format!(
                "xbrldt:targetRole {domain_role:?} of a hypercube-dimension arc has no \
                 definition extended link in this DTS"
            ),
            arc.span.unwrap_or_else(empty_span),
        )
    })?;
    let mut domains: Vec<Domain> = Vec::new();
    for (_, head_arc) in domain_network
        .dimension_domain
        .get(&concept_key)
        .into_iter()
        .flatten()
    {
        let member_role = head_arc
            .target_role
            .clone()
            .unwrap_or_else(|| domain_role.to_owned());
        if domains
            .iter()
            .any(|domain| domain.head == head_arc.to && domain.target_role == member_role)
        {
            continue;
        }
        counts.bump()?;
        let members = walk_domain(&head_arc.to, &member_role, networks, counts)?;
        domains.push(Domain {
            head: head_arc.to.clone(),
            target_role: member_role,
            members,
        });
    }
    // A hypercube-dimension arc without dimension-domain arcs has an empty
    // domain; a default member that is not in it is rejected in step 6.
    Ok(Dimension {
        concept: arc.to.clone(),
        elr: arc.elr.clone(),
        usable: arc.usable,
        target_role: arc.target_role.clone(),
        kind: DimensionKind::Explicit,
        domains,
        default: None,
    })
}

/// Walks `domain-member` arcs depth-first in arc order. A node already on the
/// current path is a cycle (Dimensions 1.0 §3.2.3); a node reached twice on
/// different paths is legal and appears once per path.
fn walk_domain(
    head: &QName,
    elr: &str,
    networks: &BTreeMap<String, Network<'_>>,
    counts: &mut Counts,
) -> Result<Vec<DomainMember>, Diagnostic> {
    let mut out = Vec::new();
    let mut path: Vec<QName> = vec![head.clone()];
    let mut on_path: HashSet<String> = HashSet::new();
    on_path.insert(head.to_clark());
    struct Frame<'a> {
        arcs: &'a [(ArcIndex, &'a Relationship)],
        next: usize,
        usable: bool,
    }
    // The walk follows the network named by the domain's targetRole; within it,
    // `domain-member` arcs of another ELR are a different network
    // (XBRL 2.1 §3.5.3.9.7.3).
    let empty: &[(ArcIndex, &Relationship)] = &[];
    let network = networks.get(elr);
    let mut stack: Vec<Frame<'_>> = Vec::new();
    stack.push(Frame {
        arcs: network
            .and_then(|network| network.domain_member.get(&head.to_clark()))
            .map_or(empty, Vec::as_slice),
        next: 0,
        usable: true,
    });
    while let Some(frame) = stack.last_mut() {
        let Some((_, arc)) = frame.arcs.get(frame.next).copied() else {
            stack.pop();
            if let Some(popped) = path.pop() {
                on_path.remove(&popped.to_clark());
            }
            continue;
        };
        frame.next += 1;
        let arc_usable = arc.usable.unwrap_or(true);
        let path_usable = frame.usable && arc_usable;
        let child = &arc.to;
        let child_key = child.to_clark();
        if on_path.contains(&child_key) {
            return Err(arc_error(
                rules::DIMENSION_CYCLE,
                format!(
                    "domain-member graph reaches {} twice on one path in ELR {elr}",
                    child.to_clark()
                ),
                arc.span.unwrap_or_else(empty_span),
            ));
        }
        path.push(child.clone());
        counts.bump()?;
        out.push(DomainMember {
            concept: child.clone(),
            depth: path.len() - 1,
            usable: arc.usable,
            path_usable,
            path: path.clone(),
        });
        on_path.insert(child_key);
        stack.push(Frame {
            arcs: network
                .and_then(|network| network.domain_member.get(&child.to_clark()))
                .map_or(empty, Vec::as_slice),
            next: 0,
            usable: path_usable,
        });
    }
    Ok(out)
}

/// Marks every domain-member arc reachable from one domain head as
/// `(ELR, parent)` in `reachable`. A node reached twice from different parents
/// is legal and appears under both; the current-path check keeps the walk
/// finite on a cycle (the cycle itself is reported by the domain walk).
fn collect_reachable(
    head: &QName,
    elr: &str,
    networks: &BTreeMap<String, Network<'_>>,
    reachable: &mut HashSet<(String, String)>,
) {
    let Some(network) = networks.get(elr) else {
        return;
    };
    let mut stack: Vec<(QName, Vec<QName>)> = vec![(head.clone(), vec![head.clone()])];
    while let Some((node, trail)) = stack.pop() {
        for (_, arc) in network
            .domain_member
            .get(&node.to_clark())
            .into_iter()
            .flatten()
        {
            reachable.insert((elr.to_owned(), arc.from.to_clark()));
            if trail.contains(&arc.to) {
                continue;
            }
            let mut below = trail.clone();
            below.push(arc.to.clone());
            stack.push((arc.to.clone(), below));
        }
    }
}
