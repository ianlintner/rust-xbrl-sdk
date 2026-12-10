//! Headless rendering of presentation-tree reports as text, HTML and CSV.
//!
//! Specification basis (revisions pinned):
//!
//! * XBRL 2.1 Recommendation 2003-12-31 with errata to 2013-02-20: presentation
//!   links and `order`/`preferredLabel` (§5.2.4), label resources and roles
//!   (§5.2.2), contexts and periods (§4.7), units (§4.8), `decimals`/`precision`
//!   (§4.6.4–4.6.6).
//! * XML 1.0 (Fifth Edition) character data and the `Char` production, for HTML
//!   escaping of `&`, `<`, `>`, `"` and `'`.
//! * RFC 4180 for CSV quoting (CRLF records, doubled quotes).
//!
//! Boundaries:
//!
//! * Input is the typed model only ([`xbrl_core::instance::Instance`],
//!   [`xbrl_taxonomy::model`]); source text is never re-parsed.
//! * Rendering never decides validity. Missing, duplicate and nil facts are shown
//!   as explicit states; no value is manufactured or silently chosen.
//! * **Dimensional contexts (bounded slice):** with a DTS, every aspect of a
//!   fact's context is resolved against an `all` hypercube declared for that
//!   fact's own concept. Facts whose aspects resolve get an axes row directly
//!   above their value row, naming each axis (hypercube, dimension, member) in
//!   hypercube/dimension declaration order then member QName; explicit members
//!   and typed member values are shown, and an unstated explicit dimension
//!   shows its declared default. One concept cannot borrow another concept's
//!   hypercube. A fact whose aspects cannot be resolved stays an explicit
//!   `[unsupported: dimensional context]` cell with its value withheld; a
//!   missing fact is never given an unsupported state. `notAll` prohibitions,
//!   Table Linkbase and filing-viewer fidelity are out of scope; `xbrl-validate`,
//!   not this crate, decides dimensional validity. SEC/ESMA profiles and
//!   certification remain out of scope.
//! * Output is deterministic: it depends only on the input values and their
//!   order. Text width is measured in `char`s (no East-Asian width tables).
//! * A presentation network is walked once per concept: a second path to an
//!   already shown node adds one `[already shown]` row, and an edge back into
//!   the current path adds `[cycle]`. No subtree is expanded twice, so output
//!   stays linear in the number of arcs even for hostile linkbases; a network
//!   consisting only of cycles is rendered from its first `from` concept.
//! * `[duplicate: N facts]` means N facts exist for the same concept and
//!   context, including facts with different units. It is an explicit display
//!   state, not an XBRL duplicate-validity verdict. Facts on abstract concepts
//!   render as empty cells; validation, not rendering, reports them.

mod build;
mod csv;
mod display;
mod html;
mod label;
mod text;

pub use build::{Cell, CellKind, RenderInput, RenderOptions, Report, Row, Table, build_reports};
pub use csv::render_csv;
pub use display::{format_accuracy, format_period, format_unit, qname_display};
pub use html::render_html;
pub use label::{STANDARD_LABEL_ROLE, select_label};
pub use text::render_text;
