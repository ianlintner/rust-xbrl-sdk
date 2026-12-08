//! Typed XBRL Dimensions 1.0 model discovered from an extension definition
//! linkbase.
//!
//! # Specification version
//!
//! * XBRL Dimensions 1.0 Recommendation 2012-01-25 with errata through
//!   2012-01-25, §2 ("xbrldt:HypercubeItem", "xbrldt:DimensionItem",
//!   "xbrldt:typedDomainRef") and §3 (definition linkbase arc roles):
//!   <https://www.xbrl.org/specification/dimensions/rec-2012-01-25/>
//!
//! # Scope and safety
//!
//! Only the extension taxonomy is interpreted. The base taxonomy is never
//! loaded, so a primary item's hypercubes are reported here, per extended link
//! role, without being unioned with hypercubes asserted in an unread base
//! (Dimensions 1.0 §2.4, "extension taxonomy"). Arc `use`/`priority` are not
//! processed here; like every other linkbase in this crate, a non-default
//! `use`/`priority` or a definition arc with an unrecognised arcrole fails
//! closed with [`crate::rules::UNSUPPORTED`]. Every query is deterministic:
//! results preserve definition-link arc order (numeric `order` first) and no
//! query iterates a hash map.

use std::collections::BTreeMap;

use xbrl_core::diagnostic::SourceSpan;
use xbrl_core::namespaces::XBRL_DT;
use xbrl_core::qname::QName;

use crate::model::Elr;

/// The XBRL Dimensions 1.0 namespace (`xbrldt` prefix by convention). It holds
/// the `hypercubeItem`/`dimensionItem` substitution groups, the
/// `typedDomainRef` attribute and the arc attributes this crate reads.
pub const XBRLDT_NS: &str = XBRL_DT;

/// Arcrole `http://xbrl.org/int/dim/arcrole/all` (Dimensions 1.0 §3.1.2).
pub const ALL: &str = "http://xbrl.org/int/dim/arcrole/all";
/// Arcrole `http://xbrl.org/int/dim/arcrole/notAll` (Dimensions 1.0 §3.1.3),
/// whose name reads backwards: the primary item is the arc target.
pub const NOT_ALL: &str = "http://xbrl.org/int/dim/arcrole/notAll";
/// Arcrole `http://xbrl.org/int/dim/arcrole/hypercube-dimension` (§3.2.1).
pub const HYPERCUBE_DIMENSION: &str = "http://xbrl.org/int/dim/arcrole/hypercube-dimension";
/// Arcrole `http://xbrl.org/int/dim/arcrole/dimension-domain` (§3.2.2).
pub const DIMENSION_DOMAIN: &str = "http://xbrl.org/int/dim/arcrole/dimension-domain";
/// Arcrole `http://xbrl.org/int/dim/arcrole/domain-member` (§3.2.3).
pub const DOMAIN_MEMBER: &str = "http://xbrl.org/int/dim/arcrole/domain-member";
/// Arcrole `http://xbrl.org/int/dim/arcrole/dimension-default` (§3.2.4).
pub const DIMENSION_DEFAULT: &str = "http://xbrl.org/int/dim/arcrole/dimension-default";

/// The `all`/`notAll` arcroles.
pub const PRIMARY_HYPERCUBE_ARCROLES: &[&str] = &[ALL, NOT_ALL];
/// The arcroles whose source is a dimension and whose target is a domain.
pub const DIMENSION_DOMAIN_ARCROLES: &[&str] = &[DIMENSION_DOMAIN, DIMENSION_DEFAULT];
/// The arcroles that walk one domain's member tree.
pub const DOMAIN_MEMBER_ARCROLES: &[&str] = &[DOMAIN_MEMBER, DIMENSION_DEFAULT];

/// Every arcrole this module interprets.
pub const ALL_ARCROLES: &[&str] = &[
    ALL,
    NOT_ALL,
    HYPERCUBE_DIMENSION,
    DIMENSION_DOMAIN,
    DOMAIN_MEMBER,
    DIMENSION_DEFAULT,
];

/// Whether `arcrole` is one this module interprets.
#[must_use]
pub fn is_dimensional_arcrole(arcrole: &str) -> bool {
    ALL_ARCROLES.contains(&arcrole)
}

/// The scope of one default member, when several `dimension-default` arcs
/// disagree: index of the default arc in [`crate::dts::Dts::relationships`].
pub type DefaultArcIndex = usize;
/// What a concept declares itself to be through its substitution group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DimensionalRole {
    /// The concept substitutes for `xbrldt:hypercubeItem`.
    Hypercube,
    /// The concept substitutes for `xbrldt:dimensionItem`.
    Dimension,
}

/// Whether `all` (every undirected combination is legal) or `notAll` (only
/// declared combinations are legal) links a primary item to a hypercube.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HypercubeKind {
    /// `all`: the closed set is "every combination not explicitly prohibited".
    All,
    /// `notAll`: only combinations present in declared hypercubes are legal.
    NotAll,
}

/// The `contextElement` of a hypercube; the attribute is mandatory on
/// `all`/`notAll` arcs (Dimensions 1.0 §3.1.2, §3.1.3), so there is no
/// default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ContextElement {
    /// `segment`: dimensional members are used in the context's segment.
    Segment,
    /// `scenario`: dimensional members are used in the context's scenario.
    Scenario,
}

impl ContextElement {
    /// Parses the lexical form of `xbrldt:contextElement`; anything other than
    /// `segment` or `scenario` is `None`.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "segment" => Some(Self::Segment),
            "scenario" => Some(Self::Scenario),
            _ => None,
        }
    }

    /// The lexical form of the attribute.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Segment => "segment",
            Self::Scenario => "scenario",
        }
    }
}

/// One hypercube as used by a primary item in one extended link role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HypercubeUse {
    /// Primary item (the `all` arc source, or the `notAll` arc target).
    pub primary_item: QName,
    /// Extended link role of the definition network the arc belongs to.
    pub elr: Elr,
    /// Hypercube concept.
    pub hypercube: QName,
    /// `all` or `notAll`.
    pub kind: HypercubeKind,
    /// `xbrldt:contextElement` attribute, always present on an accepted
    /// `all`/`notAll` arc; a missing or invalid value is a load error.
    pub context_element: ContextElement,
    /// `xbrldt:closed` attribute when present; `None` means absent.
    pub closed: Option<bool>,
    /// Span of the arc that declared this use.
    pub span: Option<SourceSpan>,
}

impl HypercubeUse {
    /// The `contextElement` of this use.
    #[must_use]
    pub fn context_element(&self) -> ContextElement {
        self.context_element
    }

    /// The effective `closed` flag; absent `xbrldt:closed` means open.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.closed.unwrap_or(false)
    }
}

/// How a dimension's domain is defined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DimensionKind {
    /// An explicit dimension: members come from `dimension-domain` /
    /// `domain-member` arcs.
    Explicit,
    /// A typed dimension: the domain is the type of the element named by
    /// `xbrldt:typedDomainRef` (Dimensions 1.0 §2.1).
    Typed {
        /// Element named by `xbrldt:typedDomainRef`, resolved through the
        /// discovering schema's XML IDs.
        typed_domain_ref: QName,
    },
}

/// One explicit dimension's domain, walked in its `targetRole` network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Domain {
    /// Domain element targeted by `dimension-domain`.
    pub head: QName,
    /// Extended link role whose `domain-member` arcs were walked: the
    /// `dimension-domain` arc's `xbrldt:targetRole` when present, else the
    /// `hypercube-dimension` arc's `xbrldt:targetRole`, else the
    /// `hypercube-dimension` arc's own extended link role (Dimensions 1.0
    /// §2.1.4).
    pub target_role: Elr,
    /// Every member below `head`, depth-first in arc order, depth-first
    /// pre-order. Does not include `head`.
    pub members: Vec<DomainMember>,
}

/// A domain member reached through `domain-member` arcs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainMember {
    /// Member concept.
    pub concept: QName,
    /// Depth below the domain head: 1 for a direct child of `head`.
    pub depth: usize,
    /// `usable` value of the `domain-member` arc that introduced this member;
    /// `None` when the attribute was absent (i.e. usable).
    pub usable: Option<bool>,
    /// Whether every member arc on the path from `head` is usable.
    pub path_usable: bool,
    /// Expanded names from the domain head down to this member, inclusive.
    pub path: Vec<QName>,
}

impl DomainMember {
    /// Whether this member may be used in instance documents: every arc on the
    /// path must be usable (Dimensions 1.0 §2.1.4).
    #[must_use]
    pub fn is_usable(&self) -> bool {
        self.path_usable
    }
}

/// The default member of an explicit dimension. A default belongs to the
/// dimension, not to a domain or an extended link role: at most one
/// `dimension-default` arc per dimension is accepted anywhere in the DTS
/// (Dimensions 1.0 §3.2.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultMember {
    /// The default member concept (the `dimension-default` arc target).
    pub member: QName,
    /// Extended link role of the `dimension-default` arc; informational, it
    /// is not part of the default's identity.
    pub elr: Elr,
}

/// One dimension reachable from a hypercube.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dimension {
    /// Dimension concept (`xbrldt:dimensionItem`).
    pub concept: QName,
    /// Extended link role of the `hypercube-dimension` arc.
    pub elr: Elr,
    /// `xbrldt:usable` attribute of the `hypercube-dimension` arc.
    pub usable: Option<bool>,
    /// `xbrldt:targetRole` attribute of the `hypercube-dimension` arc.
    pub target_role: Option<String>,
    /// Explicit or typed definition.
    pub kind: DimensionKind,
    /// Domains of an explicit dimension, in `dimension-domain` arc order. A
    /// typed dimension has no domains.
    pub domains: Vec<Domain>,
    /// The declared default member, if any. At most one per dimension.
    pub default: Option<DefaultMember>,
}

impl Dimension {
    /// Whether the dimension may be used in instance documents. Dimensions
    /// 1.0 §2.1: `usable="false"` dimensions exist only to organise the
    /// taxonomy and cannot appear in contexts.
    #[must_use]
    pub fn is_usable(&self) -> bool {
        self.usable.unwrap_or(true)
    }

    /// The typed domain element of a typed dimension.
    #[must_use]
    pub fn typed_domain_ref(&self) -> Option<&QName> {
        match &self.kind {
            DimensionKind::Typed { typed_domain_ref } => Some(typed_domain_ref),
            DimensionKind::Explicit => None,
        }
    }

    /// The default member concept, if this dimension declares one.
    #[must_use]
    pub fn default_member(&self) -> Option<&QName> {
        self.default.as_ref().map(|default| &default.member)
    }
}

/// One hypercube reached from a primary item, with its dimensions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hypercube {
    /// The defining `all` / `notAll` use.
    pub use_: HypercubeUse,
    /// Dimensions of the hypercube, in `hypercube-dimension` arc order.
    pub dimensions: Vec<Dimension>,
}

/// How a concept relates to an `xbrldt:typedDomainRef` declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypedDomainDeclaration {
    /// A typed dimension naming its domain element.
    Typed {
        /// Dimension concept.
        dimension: QName,
        /// Element named by `xbrldt:typedDomainRef`.
        typed_domain_ref: QName,
    },
    /// An `xbrldt:typedDomainRef` on a concept that is not an
    /// `xbrldt:dimensionItem`.
    Misplaced {
        /// The offending concept.
        concept: QName,
        /// Element named by `xbrldt:typedDomainRef`.
        typed_domain_ref: QName,
    },
}

impl TypedDomainDeclaration {
    /// The dimension (or misplaced concept) that carries the declaration.
    #[must_use]
    pub fn concept(&self) -> &QName {
        match self {
            Self::Typed { dimension, .. } => dimension,
            Self::Misplaced { concept, .. } => concept,
        }
    }

    /// The element named by `xbrldt:typedDomainRef`.
    #[must_use]
    pub fn typed_domain_ref(&self) -> &QName {
        match self {
            Self::Typed {
                typed_domain_ref, ..
            }
            | Self::Misplaced {
                typed_domain_ref, ..
            } => typed_domain_ref,
        }
    }
}

/// The discovered dimensional model. Queries never parse or read files.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DimensionModel {
    roles: BTreeMap<String, DimensionalRole>,
    typed_domain_refs: BTreeMap<String, QName>,
    hypercubes: Vec<Hypercube>,
}

impl DimensionModel {
    /// Builds a model from its sorted parts (crate-internal construction).
    pub(crate) fn new(
        roles: BTreeMap<String, DimensionalRole>,
        typed_domain_refs: BTreeMap<String, QName>,
        hypercubes: Vec<Hypercube>,
    ) -> Self {
        Self {
            roles,
            typed_domain_refs,
            hypercubes,
        }
    }

    /// The typed domain element declared by an `xbrldt:dimensionItem` through
    /// `xbrldt:typedDomainRef`, whether or not any hypercube uses it.
    #[must_use]
    pub fn typed_domain_ref(&self, dimension: &QName) -> Option<&QName> {
        self.typed_domain_refs.get(&dimension.to_clark())
    }

    /// Every hypercube use in the DTS, in `(ELR, primary item, arc)` order.
    #[must_use]
    pub fn hypercubes(&self) -> &[Hypercube] {
        &self.hypercubes
    }

    /// Whether `concept` was declared a hypercube.
    #[must_use]
    pub fn is_hypercube(&self, concept: &QName) -> bool {
        self.roles.get(&concept.to_clark()) == Some(&DimensionalRole::Hypercube)
    }

    /// Whether `concept` was declared a dimension.
    #[must_use]
    pub fn is_dimension(&self, concept: &QName) -> bool {
        self.roles.get(&concept.to_clark()) == Some(&DimensionalRole::Dimension)
    }

    /// The declared role of a concept, if any.
    #[must_use]
    pub fn role(&self, concept: &QName) -> Option<DimensionalRole> {
        self.roles.get(&concept.to_clark()).copied()
    }

    /// Hypercubes of one primary item, one entry per `all`/`notAll` arc, in
    /// `(ELR, numeric order, hypercube name)` order.
    #[must_use]
    pub fn hypercubes_of(&self, primary_item: &QName) -> Vec<&Hypercube> {
        self.hypercubes
            .iter()
            .filter(|hypercube| &hypercube.use_.primary_item == primary_item)
            .collect()
    }

    /// Dimensions of one hypercube within one extended link role.
    #[must_use]
    pub fn dimensions_of(&self, hypercube: &QName, elr: &str) -> Vec<&Dimension> {
        self.hypercubes
            .iter()
            .filter(|use_| &use_.use_.hypercube == hypercube && use_.use_.elr == elr)
            .flat_map(|use_| use_.dimensions.iter())
            .collect()
    }

    /// Primary items that use the hypercube `hypercube` in any ELR.
    #[must_use]
    pub fn primary_items_of(&self, hypercube: &QName) -> Vec<&QName> {
        let mut items: Vec<&QName> = self
            .hypercubes
            .iter()
            .filter(|use_| &use_.use_.hypercube == hypercube)
            .map(|use_| &use_.use_.primary_item)
            .collect();
        items.sort_by_key(|qname| qname.to_clark());
        items.dedup();
        items
    }
}
