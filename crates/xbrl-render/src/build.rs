//! Report model construction from the typed instance and presentation network.
//!
//! Presentation links: XBRL 2.1 §5.2.4. Only `Presentation` relationships are
//! used; each extended-link role (ELR) is a separate network, reported in
//! ELR-URI order. Children follow `order` (ties: input order). Roots are
//! concepts that are a `from` but never a `to` in the same ELR, in input order.
//! A network consisting only of cycles has no root; its remaining `from`
//! concepts are walked in input order so no arc is silently dropped.
//! Each concept's children are expanded at most once per ELR: a later path to
//! an already expanded concept emits a single `[already shown]` marker row,
//! and an edge back into the current path emits `[cycle]`. Output is therefore
//! linear in the number of arcs, and the walk is iterative (no stack overflow
//! on deep chains).
use std::collections::{BTreeMap, HashMap, HashSet};

use xbrl_core::instance::{
    Context, ContextPart, DimensionalMember, ExtensionNode, Fact, Instance, XBRL_DI,
};
use xbrl_core::qname::QName;
use xbrl_taxonomy::dimensions::{
    ContextElement, Dimension, DimensionModel, Hypercube, HypercubeKind,
};

use crate::display::{format_accuracy, format_period, format_unit, qname_display};
use crate::label::{STANDARD_LABEL_ROLE, select_label};
use xbrl_taxonomy::model::{Concept, Label, LinkbaseKind, Relationship};

/// Everything the renderer reads.
pub struct RenderInput<'a> {
    /// Instance.
    pub instance: &'a Instance,
    /// Relationships.
    pub relationships: &'a [Relationship],
    /// Labels.
    pub labels: &'a [Label],
    /// Concepts.
    pub concepts: &'a [Concept],
    /// Dimensional definitions used to lay out context axes. `None` keeps the
    /// fail-closed unsupported state for every dimensional context; it is the
    /// choice for callers that supply no DTS. Validation, not rendering,
    /// decides whether a stated member is valid — the renderer uses the model
    /// only to resolve aspect names and to order axes deterministically.
    pub dimensions: Option<&'a DimensionModel>,
}
/// Options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderOptions {
    /// Label role.
    pub label_role: String,
    /// Languages.
    pub languages: Vec<String>,
    /// ELR filter.
    pub elr: Option<String>,
}
impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            label_role: STANDARD_LABEL_ROLE.to_owned(),
            languages: vec!["en".to_owned()],
            elr: None,
        }
    }
}
/// Report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// ELR.
    pub elr: String,
    /// Table.
    pub table: Table,
}
/// Table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// Headers.
    pub headers: Vec<String>,
    /// One entry per header: the dimensional axes of that column, empty for a
    /// non-dimensional column. A nonempty entry adds a second header row in
    /// every output format, so an axis is never only implicit in a column id.
    pub axes: Vec<String>,
    /// Rows.
    pub rows: Vec<Row>,
}
/// Row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Depth.
    pub depth: usize,
    /// Cells.
    pub cells: Vec<Cell>,
}
/// Cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// Text.
    pub text: String,
    /// Kind.
    pub kind: CellKind,
}
/// Kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellKind {
    /// Label/concept.
    Text,
    /// Empty.
    Empty,
    /// Value.
    Value,
    /// Nil.
    Nil,
    /// Missing.
    Missing,
    /// Duplicate.
    Duplicate,
    /// Unsupported.
    Unsupported,
}
const UNSUPPORTED: &str = "[unsupported: dimensional context]";

/// Builds one report per presentation ELR (or only `options.elr`).
///
/// Columns are the contexts (instance order) referenced by facts of concepts in
/// the network, then unresolved context references in sorted order. Contexts
/// with segment or scenario content carry a second header row naming each
/// hypercube axis (hypercube, dimension, member) in declaration order when the
/// DTS resolves every aspect; otherwise they keep an explicit unsupported
/// column state with values withheld.
#[must_use]
pub fn build_reports(input: &RenderInput<'_>, options: &RenderOptions) -> Vec<Report> {
    let mut by_elr: BTreeMap<&str, Vec<&Relationship>> = BTreeMap::new();
    for r in input
        .relationships
        .iter()
        .filter(|r| r.kind == LinkbaseKind::Presentation)
    {
        if options.elr.as_deref().is_none_or(|e| e == r.elr) {
            by_elr.entry(r.elr.as_str()).or_default().push(r);
        }
    }
    by_elr
        .into_iter()
        .map(|(elr, rels)| Report {
            elr: elr.to_owned(),
            table: build_table(input, options, &rels),
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowState {
    /// First occurrence: children are expanded.
    Shown,
    /// Edge closing a cycle on the current path.
    Cycle,
    /// Subtree already expanded earlier in this ELR.
    Repeated,
}

struct Walk<'a> {
    children: HashMap<&'a QName, Vec<&'a Relationship>>,
    /// `(depth, concept, preferred label role, state)` in display order.
    rows: Vec<(usize, &'a QName, Option<&'a str>, RowState)>,
    /// Concepts whose children have already been emitted in this ELR.
    expanded: HashSet<&'a QName>,
}

enum Step<'a> {
    Enter {
        concept: &'a QName,
        depth: usize,
        pref: Option<&'a str>,
    },
    Leave,
}

impl<'a> Walk<'a> {
    /// Iterative preorder walk. Cycles are checked on the current path; a
    /// concept expanded in an earlier branch is shown once as `Repeated`
    /// instead of expanding its whole subtree again (which grew exponentially
    /// on diamond-shaped linkbases). `expanded` is shared across roots.
    fn walk_from(&mut self, concept: &'a QName, depth: usize, pref: Option<&'a str>) {
        let mut stack = vec![Step::Enter {
            concept,
            depth,
            pref,
        }];
        let mut path: Vec<&'a QName> = Vec::new();
        let mut on_path: HashSet<&'a QName> = HashSet::new();
        while let Some(step) = stack.pop() {
            match step {
                Step::Enter {
                    concept,
                    depth,
                    pref,
                } => {
                    let state = if on_path.contains(concept) {
                        RowState::Cycle
                    } else if self.expanded.contains(concept) {
                        RowState::Repeated
                    } else {
                        RowState::Shown
                    };
                    self.rows.push((depth, concept, pref, state));
                    if state != RowState::Shown {
                        continue;
                    }
                    self.expanded.insert(concept);
                    on_path.insert(concept);
                    path.push(concept);
                    stack.push(Step::Leave);
                    if let Some(kids) = self.children.get(concept) {
                        for k in kids.iter().rev() {
                            stack.push(Step::Enter {
                                concept: &k.to,
                                depth: depth + 1,
                                pref: k.preferred_label.as_deref(),
                            });
                        }
                    }
                }
                Step::Leave => {
                    let done = path.pop().expect("matching Enter frame");
                    on_path.remove(done);
                }
            }
        }
    }
}

fn build_table(input: &RenderInput<'_>, options: &RenderOptions, rels: &[&Relationship]) -> Table {
    let mut children: HashMap<&QName, Vec<&Relationship>> = HashMap::new();
    for r in rels {
        children.entry(&r.from).or_default().push(r);
    }
    for kids in children.values_mut() {
        // Stable sort: equal `order` keeps input order.
        kids.sort_by(|a, b| a.order.total_cmp(&b.order));
    }
    let targets: HashSet<&QName> = rels.iter().map(|r| &r.to).collect();
    let mut roots: Vec<&QName> = Vec::new();
    for r in rels {
        if !targets.contains(&r.from) && !roots.contains(&&r.from) {
            roots.push(&r.from);
        }
    }
    let mut walk = Walk {
        children,
        rows: Vec::new(),
        expanded: HashSet::new(),
    };
    for root in roots {
        walk.walk_from(root, 0, None);
    }
    // A network can consist only of cycles (A->B, B->A): no concept is a `from`
    // that is never a `to`, so the root walk never starts. Walk any remaining
    // `from` concepts in input order; `walk_from` marks the closing arc as a
    // cycle.
    let mut visited: HashSet<&QName> = walk.rows.iter().map(|r| r.1).collect();
    for r in rels {
        if !visited.contains(&r.from) {
            walk.walk_from(&r.from, 0, None);
            visited.extend(walk.rows.iter().map(|row| row.1));
        }
    }

    let in_tree: HashSet<&QName> = walk.rows.iter().map(|r| r.1).collect();
    let mut facts: HashMap<(&QName, &str), Vec<&Fact>> = HashMap::new();
    for f in &input.instance.facts {
        if in_tree.contains(&f.concept) {
            facts
                .entry((&f.concept, f.context_ref.as_str()))
                .or_default()
                .push(f);
        }
    }
    let used: HashSet<&str> = facts.keys().map(|k| k.1).collect();
    let known: HashSet<&str> = input
        .instance
        .contexts
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    let mut columns: Vec<(&str, Option<&Context>)> = Vec::new();
    for c in &input.instance.contexts {
        if used.contains(c.id.as_str()) && !columns.iter().any(|x| x.0 == c.id) {
            columns.push((c.id.as_str(), Some(c)));
        }
    }
    let mut unresolved: Vec<&str> = used
        .iter()
        .copied()
        .filter(|u| !known.contains(u))
        .collect();
    unresolved.sort_unstable();
    columns.extend(unresolved.into_iter().map(|u| (u, None)));

    let mut headers = vec!["Label".to_owned(), "Concept".to_owned()];
    let mut axes = vec![String::new(), String::new()];
    // Resolve axes for every column, including contexts that state no member:
    // a hypercube's default member still gives that column a declared axis.
    // `None` here means the DTS could not resolve a dimensional context.
    let column_axis: Vec<Option<String>> = columns
        .iter()
        .map(|(_id, context)| {
            context.map_or(Some(String::new()), |c| {
                let resolved = resolve_axes(input, c, &in_tree, &facts);
                if is_dimensional(c) {
                    resolved
                } else {
                    Some(resolved.unwrap_or_default())
                }
            })
        })
        .collect();
    for ((id, c), axis) in columns.iter().zip(column_axis.iter()) {
        let unsupported = axis.is_none();
        let dimensional =
            c.is_some_and(is_dimensional) || axis.as_ref().is_some_and(|a| !a.is_empty());
        headers.push(match c {
            Some(c) if dimensional && unsupported => {
                format!("{id} {} {UNSUPPORTED}", format_period(&c.period))
            }
            Some(c) if dimensional => {
                format!("{id} {} [dimensional]", format_period(&c.period))
            }
            Some(c) => format!("{id} {}", format_period(&c.period)),
            None => format!("{id} [unresolved context]"),
        });
        axes.push(match axis {
            Some(text) => text.clone(),
            None => String::new(),
        });
    }
    let abstract_names: HashSet<&QName> = input
        .concepts
        .iter()
        .filter(|c| c.is_abstract)
        .map(|c| &c.name)
        .collect();

    let rows = walk
        .rows
        .iter()
        .map(|&(depth, concept, pref, state)| {
            let role = pref.unwrap_or(&options.label_role);
            let mut label = select_label(input.labels, concept, role, &options.languages)
                .map_or_else(|| qname_display(concept), |l| l.text.clone());
            match state {
                RowState::Shown => {}
                RowState::Cycle => label.push_str(" [cycle]"),
                RowState::Repeated => label.push_str(" [already shown]"),
            }
            let mut cells = vec![
                Cell {
                    text: label,
                    kind: CellKind::Text,
                },
                Cell {
                    text: qname_display(concept),
                    kind: CellKind::Text,
                },
            ];
            for ((id, c), axis) in columns.iter().zip(column_axis.iter()) {
                cells.push(cell_for(
                    input,
                    c.as_ref().copied(),
                    facts.get(&(concept, *id)),
                    abstract_names.contains(concept),
                    state != RowState::Shown,
                    axis.is_some(),
                ));
            }
            Row { depth, cells }
        })
        .collect();
    Table {
        headers,
        axes,
        rows,
    }
}

fn is_dimensional(c: &Context) -> bool {
    c.entity.segment.as_ref().is_some_and(|s| !s.is_empty())
        || c.scenario.as_ref().is_some_and(|s| !s.is_empty())
}

fn cell_for(
    input: &RenderInput<'_>,
    context: Option<&Context>,
    facts: Option<&Vec<&Fact>>,
    is_abstract: bool,
    // Cycle or repeated occurrence: never show a value twice.
    suppressed: bool,
    // Every aspect of this dimensional context was resolved in the DTS.
    resolved: bool,
) -> Cell {
    let simple = |text: &str, kind| Cell {
        text: text.to_owned(),
        kind,
    };
    if context.is_some_and(is_dimensional) && !resolved {
        return simple(UNSUPPORTED, CellKind::Unsupported);
    }
    if is_abstract || suppressed {
        return simple("", CellKind::Empty);
    }
    match facts.map(Vec::as_slice) {
        None | Some([]) => simple("[missing]", CellKind::Missing),
        Some([one]) => match &one.value {
            None => simple("[nil]", CellKind::Nil),
            Some(v) => Cell {
                text: value_text(input, one, v),
                kind: CellKind::Value,
            },
        },
        Some(many) => Cell {
            text: format!("[duplicate: {} facts]", many.len()),
            kind: CellKind::Duplicate,
        },
    }
}

fn value_text(input: &RenderInput<'_>, fact: &Fact, value: &str) -> String {
    let mut out = value.to_owned();
    if let Some(unit_ref) = &fact.unit_ref {
        match input.instance.units.iter().find(|u| u.id == *unit_ref) {
            Some(u) => {
                out.push(' ');
                out.push_str(&format_unit(u));
            }
            None => out.push_str(&format!(" [unit {unit_ref} unresolved]")),
        }
    }
    if let Some(a) = fact.accuracy {
        out.push_str(&format!(" [{}]", format_accuracy(a)));
    }
    out
}

/// One axis of a resolved dimensional column: `(hypercube order, dimension
/// order, member QName, display text)`. The first two keys are declaration
/// order from the definition linkbase; the third makes equal declarations
/// deterministic even in a hand-built model.
type Axis = (usize, usize, String, String);

/// Returns the axis row text when every aspect of `context` can be resolved
/// against a hypercube declared for a fact in this table. `None` means fail
/// closed: the caller keeps the explicit unsupported cell state.
fn resolve_axes(
    input: &RenderInput<'_>,
    context: &Context,
    in_tree: &HashSet<&QName>,
    facts: &HashMap<(&QName, &str), Vec<&Fact>>,
) -> Option<String> {
    let model = input.dimensions?;
    // Extension content that is not an `xbrldi` member is not an aspect we can
    // lay out; it must not be mistaken for an empty set of dimensions.
    if !only_members(context.entity.segment.as_deref().unwrap_or(&[]))
        || !only_members(context.scenario.as_deref().unwrap_or(&[]))
    {
        return None;
    }
    let mut concepts: Vec<&QName> = facts
        .keys()
        .filter(|(concept, id)| *id == context.id && in_tree.contains(concept))
        .map(|(concept, _)| *concept)
        .collect();
    concepts.sort_by_key(|name| name.to_clark());
    concepts.dedup();

    let mut best: Option<Vec<Axis>> = None;
    for (hc_index, hypercube) in model.hypercubes().iter().enumerate() {
        if hypercube.use_.kind != HypercubeKind::All
            || !concepts.contains(&&hypercube.use_.primary_item)
        {
            continue;
        }
        if let Some(mut axes) = axes_of(hypercube, context) {
            for axis in &mut axes {
                axis.0 = hc_index;
            }
            // Hypercubes are visited in declaration order; the first usable
            // definition wins, so output never depends on hash iteration.
            if best.is_none() {
                best = Some(axes);
            }
        }
    }
    let mut axes = best?;
    axes.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    Some(
        axes.into_iter()
            .map(|(_, _, _, text)| text)
            .collect::<Vec<_>>()
            .join("; "),
    )
}

fn only_members(nodes: &[ExtensionNode]) -> bool {
    nodes.iter().all(|node| {
        node.name.namespace() == XBRL_DI
            && matches!(node.name.local_name(), "explicitMember" | "typedMember")
    })
}

fn axes_of(hypercube: &Hypercube, context: &Context) -> Option<Vec<Axis>> {
    let part = hypercube.use_.context_element;
    let mut axes = Vec::new();
    let mut seen: HashSet<&QName> = HashSet::new();
    for aspect in &context.dimensions {
        if !seen.insert(&aspect.dimension) {
            return None;
        }
        if part_from(aspect.part) != part {
            return None;
        }
        let (index, dim) = find_dimension(hypercube, &aspect.dimension)?;
        if !dim.is_usable() {
            return None;
        }
        let sort = member_sort(&aspect.member)?;
        let text = match &aspect.member {
            DimensionalMember::ExplicitMember { member, .. } => {
                if dim.default_member() == Some(member) || !explicit_member_usable(dim, member) {
                    return None;
                }
                format!("{}={}", qname_display(&dim.concept), qname_display(member))
            }
            DimensionalMember::TypedMember(node) => {
                if !node.children.is_empty() || dim.typed_domain_ref() != Some(&node.name) {
                    return None;
                }
                let mut value = qname_display(&node.name);
                if !node.text.is_empty() {
                    value.push('=');
                    value.push_str(&node.text);
                }
                format!("{}={value}", qname_display(&dim.concept))
            }
        };
        axes.push((0, index, sort, text));
    }
    // Dimensions 1.0 §2.7: an explicit dimension not stated in the context
    // element takes its global default. A typed dimension has no default, and
    // a dimension stated in the other context element stays stated, so no
    // value is inferred for it.
    for (index, dim) in hypercube.dimensions.iter().enumerate() {
        if seen.contains(&dim.concept) {
            continue;
        }
        if context
            .dimensions
            .iter()
            .any(|aspect| aspect.dimension == dim.concept)
        {
            return None;
        }
        if dim.is_usable() {
            if let Some(default) = dim.default_member() {
                axes.push((
                    0,
                    index,
                    default.to_clark(),
                    format!(
                        "{}={} (default)",
                        qname_display(&dim.concept),
                        qname_display(default)
                    ),
                ));
            }
        }
    }
    if let Some(first) = axes.first_mut() {
        first.3 = format!("{}: {}", qname_display(&hypercube.use_.hypercube), first.3);
    }
    Some(axes)
}

fn part_from(part: ContextPart) -> ContextElement {
    match part {
        ContextPart::Segment => ContextElement::Segment,
        ContextPart::Scenario => ContextElement::Scenario,
    }
}

fn find_dimension<'a>(hypercube: &'a Hypercube, name: &QName) -> Option<(usize, &'a Dimension)> {
    hypercube
        .dimensions
        .iter()
        .enumerate()
        .find(|(_, dim)| dim.concept == *name)
}

fn member_sort(member: &DimensionalMember) -> Option<String> {
    match member {
        DimensionalMember::ExplicitMember { member, .. } => Some(member.to_clark()),
        DimensionalMember::TypedMember(node) => Some(node.name.to_clark()),
    }
}

fn explicit_member_usable(dim: &Dimension, member: &QName) -> bool {
    dim.domains.iter().any(|domain| {
        &domain.head == member
            || domain
                .members
                .iter()
                .any(|candidate| candidate.concept == *member && candidate.is_usable())
    })
}
