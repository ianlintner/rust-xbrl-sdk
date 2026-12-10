//! XBRL Dimensions 1.0 instance-side rules (Dimensions 1.0 §2.1–2.4).
//!
//! Reads the typed aspect set `xbrl-xml` extracts from every context
//! (`xbrl_core::instance::Context::dimensions`) and the dimensional model the
//! DTS discovered (`xbrl_taxonomy::dts::Dts::dimensions`); it never re-parses a
//! document. Every check that cannot be decided from those typed models — a
//! base-taxonomy dimension that was never loaded, a member whose declaration is
//! absent from the extension DTS — is reported as [`rules::UNSUPPORTED`], never
//! as a pass.
//!
//! Normative reference: XBRL Dimensions 1.0 Recommendation 2012-01-25 with
//! errata through 2012-01-25,
//! <https://www.xbrl.org/specification/dimensions/rec-2012-01-25/>.

use std::collections::{BTreeMap, HashMap, HashSet};

use xbrl_core::diagnostic::{Diagnostic, RuleId, Severity, SourceSpan};
use xbrl_core::instance::{
    Context, ContextPart, DimensionalAspect, DimensionalMember, Fact, Instance,
};
use xbrl_core::qname::QName;
use xbrl_taxonomy::dimensions::{
    ContextElement, Dimension, DimensionKind, Hypercube, HypercubeKind,
};
use xbrl_taxonomy::dts::Dts;

use crate::rules;

/// What one context states for one dimension, after the member checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stated {
    /// A usable, valid member: the dimension is covered.
    Valid,
    /// An invalid member, or a dimension that must not be used.
    Invalid,
    /// Not decidable from the typed models (reported as unsupported).
    Undecidable,
}

/// What one context states, keyed by dimension: the outcome plus the context
/// element(s) that stated it, which is what `xbrldt:contextElement` compares.
#[derive(Debug, Clone, Default)]
struct StatedAspects(BTreeMap<String, (Stated, Vec<ContextPart>)>);

impl StatedAspects {
    fn get(&self, dimension: &QName) -> Option<Stated> {
        self.0.get(&dimension.to_clark()).map(|(stated, _)| *stated)
    }

    fn insert(&mut self, aspect: &DimensionalAspect, stated: Stated) {
        let entry = self
            .0
            .entry(aspect.dimension.to_clark())
            .or_insert((stated, Vec::new()));
        entry.1.push(aspect.part);
    }

    /// Whether `dimension` is stated anywhere in this context.
    fn stated_anywhere(&self, dimension: &QName) -> bool {
        self.0.contains_key(&dimension.to_clark())
    }

    /// Whether `dimension` is stated in `element`.
    fn stated_in(&self, dimension: &QName, element: ContextElement) -> bool {
        let part = part_of(element);
        self.0
            .get(&dimension.to_clark())
            .is_some_and(|(_, parts)| parts.contains(&part))
    }
}

/// Runs the Dimensions rule family, emitting through `emit` so the report keeps
/// its deterministic order and finding budget.
pub(crate) fn check(instance: &Instance, dts: &Dts, emit: &mut impl FnMut(Diagnostic)) {
    let mut seen: HashSet<(&str, &QName)> = HashSet::new();
    let mut per_context: BTreeMap<String, StatedAspects> = BTreeMap::new();
    for context in &instance.contexts {
        for aspect in &context.dimensions {
            // Several `all`/`notAll` uses in different ELRs may share a
            // dimension; it is one aspect of the context and is judged once.
            if !seen.insert((context.id.as_str(), &aspect.dimension)) {
                continue;
            }
            let outcome = check_member(context, aspect, dts, emit);
            per_context
                .entry(context.id.clone())
                .or_default()
                .insert(aspect, outcome);
        }
    }
    check_hypercubes(instance, dts, &per_context, emit);
}

fn finding(rule: &'static str, message: String, span: Option<SourceSpan>) -> Diagnostic {
    Diagnostic::new(
        RuleId::new(rule).expect("static rule id"),
        Severity::Error,
        message,
        span,
    )
}

/// Weakest-first combination of two outcomes.
fn merge(current: Stated, next: Stated) -> Stated {
    match (current, next) {
        (Stated::Invalid, _) | (_, Stated::Invalid) => Stated::Invalid,
        (Stated::Undecidable, _) | (_, Stated::Undecidable) => Stated::Undecidable,
        _ => Stated::Valid,
    }
}

/// §2.1: is the stated member usable in the dimension's domain (§2.1.1
/// explicit, §2.1.2 typed), and §2.2.1: is it the dimension's default?
fn check_member(
    context: &Context,
    aspect: &DimensionalAspect,
    dts: &Dts,
    emit: &mut impl FnMut(Diagnostic),
) -> Stated {
    let model = dts.dimensions();
    let span = Some(aspect.span);
    let part = aspect.part.as_str();
    let dimension = aspect.dimension.to_prefixed();
    if model.role(&aspect.dimension).is_none() && dts.concept(&aspect.dimension).is_none() {
        // The base taxonomy is never loaded, so a dimension declared there
        // cannot be declared undeclared.
        emit(finding(
            rules::UNSUPPORTED,
            format!(
                "context {:?} {part} states {dimension}, which the extension DTS does not \
                 declare; base-taxonomy dimensions are not loaded",
                context.id
            ),
            span,
        ));
        return Stated::Undecidable;
    }
    if !model.is_dimension(&aspect.dimension) {
        emit(finding(
            rules::DIMENSION_UNDECLARED,
            format!(
                "context {:?} {part} states {dimension}, which is not an xbrldt:dimensionItem",
                context.id
            ),
            span,
        ));
        return Stated::Invalid;
    }
    let dimensions = uses_of(dts, &aspect.dimension);
    if dimensions.is_empty() {
        emit(finding(
            rules::UNSUPPORTED,
            format!(
                "dimension {dimension} is used by no hypercube in an interpreted definition \
                 role, so its xbrldt:usable flag and domain cannot be checked"
            ),
            span,
        ));
        return Stated::Undecidable;
    }
    let mut outcome = Stated::Valid;
    for dim in dimensions {
        outcome = merge(outcome, check_against(context, aspect, dim, dts, emit));
    }
    outcome
}

/// Checks one stated member against one hypercube use of its dimension: the
/// `usable` flag, the default member, then explicit or typed membership.
fn check_against(
    context: &Context,
    aspect: &DimensionalAspect,
    dim: &Dimension,
    dts: &Dts,
    emit: &mut impl FnMut(Diagnostic),
) -> Stated {
    let span = Some(aspect.span);
    let part = aspect.part.as_str();
    let dimension = dim.concept.to_prefixed();
    if !dim.is_usable() {
        // §2.1: a usable="false" dimension organises the taxonomy only.
        emit(finding(
            rules::DIMENSION_MEMBER_INVALID,
            format!(
                "context {:?} {part} states {dimension}, which is xbrldt:usable=\"false\" in a \
                 hypercube that includes it",
                context.id
            ),
            span,
        ));
        return Stated::Invalid;
    }
    match &aspect.member {
        DimensionalMember::ExplicitMember { member, .. } => {
            if dim.default_member() == Some(member) {
                // §2.2.1: the default member is the value the dimension has
                // when it is not stated, so stating it is an error.
                emit(finding(
                    rules::DIMENSION_DEFAULT_STATED,
                    format!(
                        "context {:?} {part} states {}, which is the default member of \
                         {dimension}",
                        context.id,
                        member.to_prefixed()
                    ),
                    span,
                ));
                return Stated::Invalid;
            }
            explicit_member_usable(dts, dim, member, &context.id, span, emit)
        }
        DimensionalMember::TypedMember(node) => {
            let DimensionKind::Typed { typed_domain_ref } = &dim.kind else {
                emit(finding(
                    rules::DIMENSION_MEMBER_INVALID,
                    format!(
                        "context {:?} {part} gives a typed member for the explicit dimension \
                         {dimension}",
                        context.id
                    ),
                    span,
                ));
                return Stated::Invalid;
            };
            // §2.1.2: the member element must be the element named by
            // xbrldt:typedDomainRef. Its content is typed by that element's XML
            // Schema type, which this DTS does not load.
            if &node.name != typed_domain_ref {
                emit(finding(
                    rules::DIMENSION_TYPED_MEMBER_INVALID,
                    format!(
                        "context {:?} {part} gives {} as the typed member of {dimension}, whose \
                         xbrldt:typedDomainRef is {}",
                        context.id,
                        node.name.to_prefixed(),
                        typed_domain_ref.to_prefixed()
                    ),
                    span,
                ));
                return Stated::Invalid;
            }
            // Any content at all — including a complex value with only
            // whitespace as direct text — stays unsupported; never certify a
            // check that was not performed (Dimensions 1.0 §2.5.2).
            if !node.text.trim().is_empty() || !node.children.is_empty() {
                emit(finding(
                    rules::UNSUPPORTED,
                    format!(
                        "context {:?} {part} gives typed member content for {dimension}; \
                         validating it against the XML Schema type of {} is not implemented",
                        context.id,
                        typed_domain_ref.to_prefixed()
                    ),
                    span,
                ));
                return Stated::Undecidable;
            }
            // An empty value can only be certified for a string-typed domain.
            // For an `xs:date`-style domain the schema check was not performed,
            // so an empty value is unsupported, never Valid.
            let string_type = dts.concept(typed_domain_ref).is_some_and(|concept| {
                concept.type_name.to_clark() == "{http://www.w3.org/2001/XMLSchema}string"
            });
            if !string_type {
                emit(finding(
                    rules::UNSUPPORTED,
                    format!(
                        "context {:?} {part} gives an empty typed member for {dimension}; \
                         validating it against the XML Schema type of {} is not implemented",
                        context.id,
                        typed_domain_ref.to_prefixed()
                    ),
                    span,
                ));
                return Stated::Undecidable;
            }
            Stated::Valid
        }
    }
}

/// §2.1.1: an explicit member must be in the dimension's domain and every
/// `domain-member` arc on its path must be usable (§2.1.4).
fn explicit_member_usable(
    dts: &Dts,
    dim: &Dimension,
    member: &QName,
    context_id: &str,
    span: Option<SourceSpan>,
    emit: &mut impl FnMut(Diagnostic),
) -> Stated {
    let mut in_domain = false;
    let mut unusable = false;
    for domain in &dim.domains {
        if &domain.head == member {
            in_domain = true;
        }
        if let Some(found) = domain
            .members
            .iter()
            .find(|candidate| &candidate.concept == member)
        {
            in_domain = true;
            unusable |= !found.is_usable();
        }
    }
    if unusable {
        emit(finding(
            rules::DIMENSION_MEMBER_INVALID,
            format!(
                "context {context_id:?} states {}, whose domain-member path below {} is \
                 xbrldt:usable=\"false\"",
                member.to_prefixed(),
                dim.concept.to_prefixed()
            ),
            span,
        ));
        return Stated::Invalid;
    }
    if in_domain {
        return Stated::Valid;
    }
    if dts.concept(member).is_some() {
        emit(finding(
            rules::DIMENSION_MEMBER_INVALID,
            format!(
                "context {context_id:?} states {}, which is not in the domain of {}",
                member.to_prefixed(),
                dim.concept.to_prefixed()
            ),
            span,
        ));
        return Stated::Invalid;
    }
    emit(finding(
        rules::UNSUPPORTED,
        format!(
            "context {context_id:?} states {}, which the extension DTS does not declare; \
             base-taxonomy members are not loaded",
            member.to_prefixed()
        ),
        span,
    ));
    Stated::Undecidable
}

/// Every declared use of `dimension`, one per extended link role.
fn uses_of<'a>(dts: &'a Dts, dimension: &QName) -> Vec<&'a Dimension> {
    let mut uses: Vec<&Dimension> = Vec::new();
    let mut seen: HashSet<(&str, &str)> = HashSet::new();
    for hypercube in dts.dimensions().hypercubes() {
        for dim in &hypercube.dimensions {
            if &dim.concept == dimension
                && seen.insert((dim.elr.as_str(), hypercube.use_.hypercube.local_name()))
            {
                uses.push(dim);
            }
        }
    }
    uses
}

fn part_of(element: ContextElement) -> ContextPart {
    match element {
        ContextElement::Segment => ContextPart::Segment,
        ContextElement::Scenario => ContextPart::Scenario,
    }
}

/// The context's stated aspects in `element`, in document order.
fn stated_in(context: &Context, element: ContextElement) -> Vec<&DimensionalAspect> {
    let part = part_of(element);
    context
        .dimensions
        .iter()
        .filter(|aspect| aspect.part == part)
        .collect()
}

/// §2.3.1 (all) and §2.4 (notAll): is the fact dimensional-valid in its context?
///
/// A primary item may use several hypercubes: every `all` use must accept the
/// context. A `notAll` use is the negation of a hypercube: the context is
/// dimensionally valid only when it does *not* match the declared combination
/// (Dimensions 1.0 §2.3.1, arcrole `notAll`; §3.1.2 Figure 3).
fn check_hypercubes(
    instance: &Instance,
    dts: &Dts,
    per_context: &BTreeMap<String, StatedAspects>,
    emit: &mut impl FnMut(Diagnostic),
) {
    let model = dts.dimensions();
    let none = StatedAspects::default();
    let contexts: HashMap<&str, &Context> = instance
        .contexts
        .iter()
        .map(|context| (context.id.as_str(), context))
        .collect();
    for fact in &instance.facts {
        let Some(context) = contexts.get(fact.context_ref.as_str()) else {
            continue; // The reference rule reports an unresolved contextRef.
        };
        let stated = per_context.get(&context.id).unwrap_or(&none);
        let uses = model.hypercubes_of(&fact.concept);
        if uses.is_empty() {
            continue;
        }
        let not_all: Vec<&Hypercube> = uses
            .iter()
            .copied()
            .filter(|hypercube| hypercube.use_.kind == HypercubeKind::NotAll)
            .collect();
        if !not_all.is_empty()
            && not_all
                .iter()
                .any(|hypercube| combination_matches(context, hypercube, stated))
        {
            emit(finding(
                rules::DIMENSION_HYPERCUBE_INVALID,
                format!(
                    "{}: context {:?} matches the combination prohibited by the notAll hypercube(s) \
                     {}",
                    fact.concept.to_prefixed(),
                    context.id,
                    not_all
                        .iter()
                        .map(|hypercube| hypercube.use_.hypercube.to_prefixed())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                Some(fact.span),
            ));
        }
        for hypercube in &uses {
            check_use(context, fact, hypercube, stated, emit);
        }
    }
}

/// Dimensions 1.0 §2.7 / §3.1.4.1: an unreported explicit dimension takes its
/// declared default member, which is global to the DTS (§2.7.1).
/// A stated value in the hypercube's own contextElement always wins. A
/// dimension reported anywhere else in the context is still reported, so it
/// cannot fall back to its default here (Dimensions 1.0 §2.7 / §3.1.4.1). A
/// typed dimension cannot have a default, so it has no inferred value.
fn effective_value(
    dim: &Dimension,
    stated: &StatedAspects,
    element: ContextElement,
) -> Option<Stated> {
    if stated.stated_in(&dim.concept, element) {
        return stated.get(&dim.concept);
    }
    if stated.stated_anywhere(&dim.concept) {
        return None;
    }
    // An unusable dimension cannot appear in a context (§2.1), so its global
    // default cannot supply a value for this use either.
    if !dim.is_usable() {
        return None;
    }
    dim.default_member().map(|_| Stated::Valid)
}

/// One declared combination of a `notAll` use. A closed hypercube (§2.1.2)
/// cannot be matched when the context states a dimension it does not declare;
/// an open one can. Every usable dimension must have a value in the
/// hypercube's contextElement, either stated or inferred from its default.
fn combination_matches(context: &Context, hypercube: &Hypercube, stated: &StatedAspects) -> bool {
    let element = hypercube.use_.context_element;
    let members = stated_in(context, element);
    if hypercube.dimensions.is_empty()
        || !(!members.is_empty()
            || hypercube
                .dimensions
                .iter()
                .any(|dim| dim.is_usable() && dim.default_member().is_some()))
    {
        // No stated member and no inferable default: the context describes no
        // combination, so there is nothing for a notAll use to prohibit.
        return false;
    }
    let declared = |aspect: &DimensionalAspect| {
        hypercube
            .dimensions
            .iter()
            .any(|dim| dim.concept == aspect.dimension)
    };
    if hypercube.use_.is_closed() && !members.iter().all(|aspect| declared(aspect)) {
        return false;
    }
    hypercube
        .dimensions
        .iter()
        .all(|dim| !dim.is_usable() || effective_value(dim, stated, element) == Some(Stated::Valid))
}

/// One `all`/`notAll` use of `fact.concept` against the context's members:
/// `usable`, `closed`, `contextElement` and, for `all`, completeness.
fn check_use(
    context: &Context,
    fact: &Fact,
    hypercube: &Hypercube,
    stated: &StatedAspects,
    emit: &mut impl FnMut(Diagnostic),
) {
    let use_ = &hypercube.use_;
    let members = stated_in(context, use_.context_element);
    // §2.1: a usable="false" dimension stated in this hypercube is reported
    // once on the context (DIMENSION_MEMBER_INVALID); the fact is not charged
    // a second time for the same defect.
    // §2.1.2 / §2.4: for a positive (`all`) hypercube, `closed="true"`
    // prohibits every dimension the hypercube does not declare, in the
    // hypercube's own contextElement. For a negative (`notAll`) use, closure
    // instead limits which combinations the negation matches; an extra
    // dimension there makes the negated hypercube valid, so no violation.
    if use_.is_closed() && use_.kind == HypercubeKind::All {
        for aspect in &members {
            if !hypercube
                .dimensions
                .iter()
                .any(|dim| dim.concept == aspect.dimension)
            {
                emit(finding(
                    rules::DIMENSION_HYPERCUBE_INVALID,
                    format!(
                        "{}: context {:?} states {}, which the closed hypercube {} does not \
                         declare in {}",
                        fact.concept.to_prefixed(),
                        context.id,
                        aspect.dimension.to_prefixed(),
                        use_.hypercube.to_prefixed(),
                        use_.context_element.as_str()
                    ),
                    Some(aspect.span),
                ));
            }
        }
    }
    if use_.kind != HypercubeKind::All {
        return;
    }
    // §2.3: a primary item with an `all` hypercube must be combined with a
    // usable member of every usable dimension of that hypercube, stated in the
    // hypercube's contextElement.
    for dim in &hypercube.dimensions {
        if !dim.is_usable() {
            continue;
        }
        let value = effective_value(dim, stated, use_.context_element);
        if value == Some(Stated::Valid) ||
            // An invalid member in this contextElement is already reported on
            // the context; an `all` use does not charge the fact twice.
            (use_.kind == HypercubeKind::All && value == Some(Stated::Invalid))
        {
            continue;
        }
        emit(finding(
            rules::DIMENSION_HYPERCUBE_INVALID,
            format!(
                "{}: context {:?} states no member for {} in {}, and it has no default, \
                 which the all hypercube {} requires",
                fact.concept.to_prefixed(),
                context.id,
                dim.concept.to_prefixed(),
                use_.context_element.as_str(),
                use_.hypercube.to_prefixed()
            ),
            Some(fact.span),
        ));
    }
}
