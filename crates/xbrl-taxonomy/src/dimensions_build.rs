//! Discovery of the XBRL Dimensions 1.0 model from definition linkbases.
//!
//! Split from [`crate::dts`] so both files stay readable; the entry point is
//! [`build_dimensions`], called once per DTS after every document, concept,
//! XML ID and relationship is known.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use xbrl_core::diagnostic::{Diagnostic, SourceSpan};
use xbrl_core::qname::QName;
use xbrl_xml::uri::Uri;

use crate::dimensions::{
    self, ContextElement, DefaultMember, Dimension, DimensionKind, DimensionModel,
    DimensionalRole, Domain, DomainMember, Hypercube, HypercubeKind, HypercubeUse,
    TypedDomainDeclaration,
};
use crate::dts::{check_limit, diagnostic, empty_span, arc_error, ParsedDocument, RawTypedDomain};
use crate::model::{Concept, LinkbaseKind, Relationship};
use crate::rules;

type ArcIndex = usize;

/// Arc coordinates: extended link role and source concept, in Clark notation.

/// One definition extended link role and every dimensional arc it holds.
struct Network<'a> {
    elr: String,
    /// `all` / `notAll` arcs, grouped by hypercube concept.
    primary: BTreeMap<String, Vec<(ArcIndex, &'a Relationship)>>,
    /// `hypercube-dimension` arcs, grouped by hypercube concept.
    hypercube_dimension: BTreeMap<String, Vec<(ArcIndex, &'a Relationship)>>,
    /// `dimension-domain` arcs, grouped by dimension concept.
    dimension_domain: BTreeMap<String, Vec<(ArcIndex, &'a Relationship)>>,
    /// `dimension-default` arcs, grouped by dimension concept.
    dimension_default: BTreeMap<String, Vec<(ArcIndex, &'a Relationship)>>,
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
            dimension_default: BTreeMap::new(),
            domain_member: BTreeMap::new(),
        }
    }

    fn push(&mut self, role: DimensionalRole, concept: &QName, arc: (ArcIndex, &'a Relationship)) {
        let map = match role {
            DimensionalRole::Hypercube => &mut self.hypercube_dimension,
            DimensionalRole::Dimension => &mut self.dimension_domain,
        };
        map.entry(concept.to_clark()).or_default().push(arc);
    }
}

pub(crate) fn build_dimensions(
    parsed: &[(String, ParsedDocument)],
    concepts: &[Concept],
    concept_index: &HashMap<String, usize>,
    ids: &HashMap<(PathBuf, String), Option<QName>>,
    alias_paths: &HashMap<String, PathBuf>,
    aliases: &HashMap<PathBuf, HashSet<String>>,
    relationships: &[Relationship],
    max_items: usize,
) -> Result<DimensionModel, Diagnostic> {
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
    let mut declarations: Vec<TypedDomainDeclaration> = Vec::new();
    for (_uri, parsed) in parsed {
        let ParsedDocument::Schema(schema) = parsed else {
            continue;
        };
        for declaration in &schema.typed_domains {
            let target = resolved_typed_domain(
                declaration,
                ids,
                alias_paths,
                aliases,
                &schema.element_ids,
            )?;
            match roles.get(&declaration.concept.to_clark()) {
                Some(DimensionalRole::Dimension) => {
                    declarations.push(TypedDomainDeclaration::Typed {
                        dimension: declaration.concept.clone(),
                        typed_domain_ref: target,
                    });
                }
                _ => declarations.push(TypedDomainDeclaration::Misplaced {
                    concept: declaration.concept.clone(),
                    typed_domain_ref: target,
                }),
            }
        }
    }
    // Every typed-domain declaration must be on an xbrldt:dimensionItem.
    for declaration in &declarations {
        if let TypedDomainDeclaration::Misplaced { concept, .. } = declaration {
            return Err(diagnostic(
                rules::INVALID_STRUCTURE,
                format!(
                    "xbrldt:typedDomainRef is declared on {}, which is not an \
                     xbrldt:dimensionItem",
                    concept.to_clark()
                ),
                None,
            ));
        }
    }
    let mut typed_domain_refs: BTreeMap<String, QName> = BTreeMap::new();
    for declaration in &declarations {
        if let TypedDomainDeclaration::Typed {
            dimension,
            typed_domain_ref,
        } = declaration
        {
            typed_domain_refs
                .entry(dimension.to_clark())
                .or_insert_with(|| typed_domain_ref.clone());
        }
    }

    // 2. Index the dimensional arcs by extended link role, preserving
    // document order. Arc roles are checked against the declared role of each
    // endpoint as they are read.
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
                network.push(
                    DimensionalRole::Hypercube,
                    &arc.from,
                    (index, arc),
                );
            }
            dimensions::DIMENSION_DOMAIN => {
                require_role(
                    &roles,
                    concept_index,
                    &arc.from,
                    DimensionalRole::Dimension,
                    arc,
                )?;
                network.push(
                    DimensionalRole::Dimension,
                    &arc.from,
                    (index, arc),
                );
            }
            dimensions::DIMENSION_DEFAULT => {
                require_role(
                    &roles,
                    concept_index,
                    &arc.from,
                    DimensionalRole::Dimension,
                    arc,
                )?;
                network
                    .dimension_default
                    .entry(arc.from.to_clark())
                    .or_default()
                    .push((index, arc));
                defaults
                    .entry(arc.from.to_clark())
                    .or_default()
                    .push((index, arc));
            }
            dimensions::DOMAIN_MEMBER => {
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
    // (Dimensions 1.0 §3.2.4; errata xbrldte:TooManyDefaultMembersError).
    let mut default_members: BTreeMap<String, DefaultMember> = BTreeMap::new();
    for (dimension, arcs) in &defaults {
        if typed_domain_refs.contains_key(dimension) {
            return Err(arc_error(
                rules::DIMENSION_DEFAULT_ON_TYPED,
                format!("dimension-default names the typed dimension {dimension}"),
                arcs[0].1.span.unwrap_or_else(empty_span),
            ));
        }
        let mut targets: Vec<&QName> = arcs.iter().map(|(_, arc)| &arc.to).collect();
        targets.sort_by_key(|target| target.to_clark());
        targets.dedup();
        if targets.len() > 1 {
            return Err(diagnostic(
                rules::MULTIPLE_DIMENSION_DEFAULT,
                format!(
                    "{dimension} has dimension-default arcs to {} different members",
                    targets.len()
                ),
                arcs[0].1.span,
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
    // cannot also carry dimension-domain or domain-member data.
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

    // 5. One hypercube per (ELR, hypercube, primary item): the arcs of one
    // network that assert the same use are merged.
    let mut counts = Counts {
        total: 0,
        max: max_items,
    };
    let mut merged: Vec<(String, String, String, Vec<(ArcIndex, &Relationship)>)> = Vec::new();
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
                match merged
                    .iter_mut()
                    .find(|entry| (&entry.0, &entry.1, &entry.2) == (&key.0, &key.1, &key.2))
                {
                    Some(entry) => entry.3.push((*index, *arc)),
                    None => merged.push((key.0, key.1, key.2, vec![(*index, *arc)])),
                }
            }
        }
    }

    let mut hypercubes: Vec<Hypercube> = Vec::new();
    for (elr, hypercube_key, primary_key, arcs) in merged {
        let network = &networks[&elr];
        let use_ = hypercube_use(&arcs)?;
        let (primary_of_use, cube) = (&use_.primary_item.to_clark(), &use_.hypercube.to_clark());
        if primary_of_use != &primary_key || cube != &hypercube_key {
            return Err(arc_error(
                rules::INVALID_STRUCTURE,
                "all/notAll arcs disagree on which element is the primary item or the hypercube",
                arcs[0].1.span.unwrap_or_else(empty_span),
            ));
        }
        let mut dimensions: Vec<Dimension> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for (_, arc) in network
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
                network,
                &networks,
                &typed_domain_refs,
                &default_members,
                &mut counts,
            )?);
        }
        hypercubes.push(Hypercube {
            use_: use_,
            dimensions,
        });
    }

    // 6. The default is a property of the dimension, attached to every use of
    // it whichever ELR declares it, and must be a member of the dimension's own
    // domain tree (Dimensions 1.0 §2.2.1). Membership is read from the
    // domain-member arcs of every explicit use: a default is checked once per
    // dimension, not once per hypercube use.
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
                return Err(diagnostic(
                    rules::DIMENSION_DEFAULT_NOT_MEMBER,
                    format!(
                        "default member {} of {} is not a member of its domain",
                        default.member.to_clark(),
                        dimension.concept.to_clark()
                    ),
                    default_span(dimension, hypercube.use_.span),
                ));
            }
        }
    }

    // 7. Every domain-member arc must be reachable from a domain head walked
    // from a dimension; a dimension-domain arc must belong to a dimension that
    // some hypercube-dimension arc introduces in the same ELR.
    // A `hypercube-dimension` arc with a `targetRole` looks its dimension-domain
    // arcs up in that role's network (Dimensions 1.0 §2.1.4).
    let anchored: HashSet<String> = networks
        .values()
        .flat_map(|network| {
            network
                .hypercube_dimension
                .values()
                .flatten()
                .flat_map(|(_, arc)| [arc.elr.clone(), arc.target_role.clone().unwrap_or_default()])
        })
        .collect();
    for network in networks.values() {
        for arcs in network.dimension_domain.values() {
            let (_, arc) = arcs[0];
            if !anchored.contains(&network.elr) {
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
    let mut reachable: HashSet<(String, String, String)> = HashSet::new();
    for hypercube in &hypercubes {
        for dimension in &hypercube.dimensions {
            if let Some(default) = &dimension.default {
                // Members below a default member are part of the domain: walk
                // the default member's own slice in its declaring network.
                collect_reachable(&default.member, &default.elr, &networks, &mut reachable);
            }
            for domain in &dimension.domains {
                collect_reachable(&domain.head, &domain.target_role, &networks, &mut reachable);
            }
            // A `hypercube-dimension` `targetRole` names the network its
            // dimension-domain arcs live in; that domain head owns the member
            // tree even though the domain arcs sit in another ELR.
            if let Some(role) = &dimension.target_role {
                if let Some(source) = networks.get(role) {
                    for (_, arc) in source
                        .dimension_domain
                        .get(&dimension.concept.to_clark())
                        .into_iter()
                        .flatten()
                    {
                        let walk_role = arc.target_role.clone().unwrap_or_else(|| role.clone());
                        collect_reachable(&arc.to, &walk_role, &networks, &mut reachable);
                    }
                }
            }
        }
    }
    for network in networks.values() {
        for arcs in network.domain_member.values() {
            for (_, arc) in arcs {
                let key = (arc.elr.clone(), arc.from.to_clark(), arc.to.to_clark());
                if !reachable.contains(&key) {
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


fn default_span(dimension: &Dimension, fallback: Option<SourceSpan>) -> Option<SourceSpan> {
    let _ = dimension;
    fallback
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

/// One `xbrldt:typedDomainRef`: the fragment must name an element declaration
/// of a discovered schema of the DTS, never an undiscovered document, a type
/// or the schema root (Dimensions 1.0 §2.1).
fn resolved_typed_domain(
    declaration: &RawTypedDomain,
    ids: &HashMap<(PathBuf, String), Option<QName>>,
    alias_paths: &HashMap<String, PathBuf>,
    aliases: &HashMap<PathBuf, HashSet<String>>,
    element_ids: &HashMap<String, Option<QName>>,
) -> Result<QName, Diagnostic> {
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
    // The named document must be discovered and its fragment must name an
    // element declaration (not a type, not the schema root).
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
                // The element id is shared with `ids`, which already holds the
                // resolved concept name (or `None` for a non-concept target).
                ids.get(&(path.clone(), fragment.to_owned())).cloned().flatten()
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
    Ok(resolved)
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
                    "conflicting {:?} arcs assert one hypercube use with different \
                     kind, xbrldt:contextElement or xbrldt:closed",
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

/// Resolves one `hypercube-dimension` arc into a [`Dimension`]. An explicit
/// dimension's domain heads come from `dimension-domain` arcs in the same
/// extended link; the member tree is walked in the `dimension-domain` arc's
/// `xbrldt:targetRole` when present, else the `hypercube-dimension` arc's
/// `xbrldt:targetRole`, else the arc's own ELR (Dimensions 1.0 §2.1.4). Typed
/// dimensions carry their declared domain element and no domains.
fn resolve_dimension(
    arc: &Relationship,
    network: &Network<'_>,
    networks: &BTreeMap<String, Network<'_>>,
    typed_domain_refs: &BTreeMap<String, QName>,
    default_members: &BTreeMap<String, DefaultMember>,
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
    let fallback_role = arc.target_role.clone().unwrap_or_else(|| arc.elr.clone());
    let mut domains: Vec<Domain> = Vec::new();
    for (_, head_arc) in network.dimension_domain.get(&concept_key).into_iter().flatten() {
        let target_role = head_arc
            .target_role
            .clone()
            .unwrap_or_else(|| fallback_role.clone());
        if domains
            .iter()
            .any(|domain| domain.head == head_arc.to && domain.target_role == target_role)
        {
            continue;
        }
        counts.bump()?;
        let members = walk_domain(&head_arc.to, &target_role, networks, counts)?;
        domains.push(Domain {
            head: head_arc.to.clone(),
            target_role,
            members,
        });
    }
    // An explicit dimension's domain heads come from its `dimension-domain`
    // arcs in the same extended link (Dimensions 1.0 §2.1.4); `xbrldt:
    // targetRole` sends only the member walk into another role's network. A
    // `dimension-default` may live in another ELR; that ELR is only where its
    // own member slice is read from.
    let mut domains: Vec<Domain> = Vec::new();
    let default_elr = default_members
        .get(&concept_key)
        .map(|default| default.elr.as_str())
        .unwrap_or(arc.elr.as_str());
    let mut domains: Vec<Domain> = Vec::new();
    for (_, head_arc) in network
        .dimension_domain
        .get(&concept_key)
        .into_iter()
        .flatten()
    {
        let target_role = head_arc
            .target_role
            .clone()
            .unwrap_or_else(|| fallback_role.clone());
        if domains
            .iter()
            .any(|domain| domain.head == head_arc.to && domain.target_role == target_role)
        {
            continue;
        }
        counts.bump()?;
        let members = walk_domain(&head_arc.to, &target_role, networks, counts)?;
        domains.push(Domain {
            head: head_arc.to.clone(),
            target_role,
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
    // The walk stays inside one network: `domain-member` arcs of another ELR
    // are a different network (XBRL 2.1 §3.5.3.9.7.3).
    let Some(network) = networks.get(elr) else {
        return Ok(out);
    };
    let empty: &[(ArcIndex, &Relationship)] = &[];
    let mut stack: Vec<Frame<'_>> = Vec::new();
    stack.push(Frame {
        arcs: network
            .domain_member
            .get(&head.to_clark())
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
                .domain_member
                .get(&child.to_clark())
                .map_or(empty, Vec::as_slice),
            next: 0,
            usable: path_usable,
        });
    }
    Ok(out)
}

/// Marks every domain-member arc reachable from one domain head.
fn collect_reachable(
    head: &QName,
    elr: &str,
    networks: &BTreeMap<String, Network<'_>>,
    reachable: &mut HashSet<(String, String, String)>,
) {
    let Some(network) = networks.get(elr) else {
        return;
    };
    let mut stack: Vec<QName> = vec![head.clone()];
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(head.to_clark());
    while let Some(node) = stack.pop() {
        for (_, arc) in network
            .domain_member
            .get(&node.to_clark())
            .into_iter()
            .flatten()
        {
            reachable.insert((elr.to_owned(), arc.from.to_clark(), arc.to.to_clark()));
            if seen.insert(arc.to.to_clark()) {
                stack.push(arc.to.clone());
            }
        }
    }
}
