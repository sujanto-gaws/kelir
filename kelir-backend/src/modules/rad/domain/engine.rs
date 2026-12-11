//! The rule engine around the evaluator — catalogue, dependency graph, cycle
//! detection (FR-RAD-006, [#338], decision **D-2**).
//!
//! **An evaluator answers *what does this expression compute*. An engine
//! answers *which* expressions run, *in what order*, and *what a failure
//! means*.** [`super::super::evaluator`] has been the first half since Sprint 7;
//! this is the second, and until it existed the order a definition's
//! calculations ran in was the order its author happened to type them.
//!
//! # The three questions, and where each is answered
//!
//! **Which rules run** is [`ScopeCatalogue`]. Every `data` component in a scope
//! is resolved against both companion registries: its `rules[].rule` names
//! against the [Validation Rule
//! Registry](../../../../../docs/schema/JFSS%20Validation%20Rule%20Registry.md)
//! (through [`super::validation::is_registered`], so there is one catalogue and
//! not two), and its `calculate` and `conditional.logic` operators against the
//! [Calculation Rule
//! Registry](../../../../../docs/schema/JFSS%20Calculation%20Rule%20Registry.md)
//! (through [`super::jfss::check_operators`], for the same reason). A display's,
//! a layout's and an action's expressions meet the same two registries in a
//! walk of their own beside it, so the catalogue stays `data` only (#948).
//! **A name
//! outside a registry is refused where the definition is written, not where it
//! is filled in.** Until this module, an unregistered `rules[].rule` was
//! discovered at submit — by the person typing, who cannot fix it — and the
//! form had by then been published and filled in.
//!
//! **In what order** is [`evaluation_order`]. JFSS §9.2 asks for topological
//! order and the [system design](../../../../../docs/design/01.%20System%20Design%20Document.md)
//! §8.2.2 recorded that it was not being done: a repeated definition-order pass
//! stood in for it until this sprint, converging on the same answer for any
//! acyclic definition by running the whole scope up to `n + 1` times. The graph
//! replaces that with one pass, and — more to the point — makes the *cycle* a
//! property of the definition rather than a loop that failed to settle.
//!
//! **What a failure means** is split by moment, which is the whole of why the
//! graph is built twice. At **publish**, a cycle is a
//! [`ValidationDetail`] against the definition and the form does not go live
//! (JFSS S12.2: *"a schema whose `calculate` or `conditional` expressions form a
//! dependency cycle is **invalid**"*). At **submit**,
//! [`super::super::service::evaluation`] asks for the same order and maps the
//! same cycle onto an S10.3 error, because a definition published before this
//! check existed is still out there and a 500 is the wrong answer to it.
//!
//! # The graph is over `var` references, in both properties
//!
//! S12.2 is explicit about both halves: *"implementations MUST build the graph
//! from every `{"var": ...}` reference in **both** properties"*. So a
//! `conditional` that reads a field is an edge exactly as a `calculate` that
//! reads one is, and a cycle running through a `conditional` is refused with
//! the rest. That is not a technicality — `grand_total` calculating from
//! `approval_reason` while `approval_reason`'s `conditional` reads
//! `grand_total` is a form whose stored shape depends on the order two
//! expressions happened to run in.
//!
//! **A scope is a record, not the document.** A repeater's row template is its
//! own graph, because a `key` inside one addresses a property of the *row*
//! (§4.3.1) — which is what makes `line_total` reading `quantity` mean the same
//! row's quantity, and what stops a top-level field of the same name from
//! joining that cycle.
//!
//! [#338]: https://github.com/sujanto-gaws/kelir/issues/338

use std::collections::{BTreeSet, HashMap};

use serde_json::Value;

use super::jfss::{
    check_operators, container_children_at, data_key, role_of, row_template, CALCULATE_OPERATORS,
    CONDITIONAL_OPERATORS,
};
use super::validation::{
    is_registered, refuse_pattern, BacktrackingShape, DivergentConstruct, PatternRefusal,
};
use crate::error::ValidationDetail;

/// The S10.3 `code` a cyclic definition carries, at either moment.
pub(crate) const CALCULATION_CYCLE: &str = "CALCULATION_CYCLE";

/// The S10.3 `code` a form's expression carries at publish when it reads a path
/// no reader of the definition can name ([#822], **D-135**), or a `calculate`
/// carries when it reads the whole record ([#936], **D-137** B).
///
/// **`rad`'s own, not `workflow`'s `CONDITION_PATH_COMPUTED`**, whose message
/// cites JWSS: `workflow` imports this module, and not the other way round. One
/// shape, one scan, and a code per standard.
///
/// [#822]: https://github.com/sujanto-gaws/kelir/issues/822
/// [#936]: https://github.com/sujanto-gaws/kelir/issues/936
pub(crate) const EXPRESSION_PATH_COMPUTED: &str = "EXPRESSION_PATH_COMPUTED";

/// The S10.3 `code` a rule name outside the Validation Rule Registry carries.
///
/// The same string [`super::super::service::evaluation`] raises at submit, and
/// deliberately so: it is one defect reported at two moments, and a builder
/// that learns to handle the code at publish handles it wherever it appears.
pub(crate) const RULE_NOT_REGISTERED: &str = "RULE_NOT_REGISTERED";

/// The S10.3 `code` a pattern this backend cannot compile carries.
///
/// **The defect it ends is a field nobody can fill.** `matches_pattern` maps a
/// compile error to `false`, so a stored lookahead — the commonest custom
/// pattern there is, password complexity — rejected every value with no error
/// naming the pattern. That is the right verdict at submit, where a rule that
/// could not be applied has not been satisfied, and the wrong moment: the
/// definition should not have been stored ([#391], **D-15**).
///
/// [#391]: https://github.com/sujanto-gaws/kelir/issues/391
pub(crate) const PATTERN_NOT_COMPILABLE: &str = "PATTERN_NOT_COMPILABLE";

/// The S10.3 `code` a bare `\d`, `\w` or `\s` carries.
///
/// **The silent half of the same decision.** It compiles on both sides and
/// means different things — ECMA-262's `\d` is ASCII, this crate's is Unicode
/// `Nd` — so a `both`-scoped rule reaches opposite verdicts on one input with
/// nothing raised on either side. A rule the two runtimes decide differently is
/// worse than one only the server enforces, which is the
/// [Validation Rule Registry](../../../../../docs/schema/JFSS%20Validation%20Rule%20Registry.md)
/// §1 Semantic Parity requirement in its own words.
pub(crate) const PATTERN_CLASS_NOT_PINNED: &str = "PATTERN_CLASS_NOT_PINNED";

/// A construct whose meaning differs between the two engines and which **has no
/// spelling both accept** — `\b` and `\B`.
///
/// **It is a separate code from [`PATTERN_CLASS_NOT_PINNED`] because the remedy
/// is different in kind.** A class can be written out; a boundary cannot, so an
/// author reading this one has to re-express the intent rather than transcribe
/// it ([#413](https://github.com/sujanto-gaws/kelir/issues/413)).
pub(crate) const PATTERN_CONSTRUCT_NOT_PORTABLE: &str = "PATTERN_CONSTRUCT_NOT_PORTABLE";

/// A pattern in a shape the browser's engine may take exponential time on: a
/// group repeated without an upper bound around one repeated item or an
/// alternation, such as `(a+)+` or `(cat|dog)+`.
///
/// **It is a separate code because the remedy differs in kind again.** The
/// refusal is not about a construct the two sides spell differently; the
/// browser backtracks and this crate does not, so the rewrite changes the
/// shape rather than a construct
/// ([#604](https://github.com/sujanto-gaws/kelir/issues/604), **D-93**).
pub(crate) const PATTERN_BACKTRACKING_SHAPE: &str = "PATTERN_BACKTRACKING_SHAPE";

/// The S10.3 `code` a rule carries when the parameter it cannot work without is
/// absent, `""` or `[]`.
///
/// **The defect it ends is a rule that does nothing, or refuses everything,
/// silently** ([#722]). The meta-schema requires `params` and accepts any
/// object in it, so a `oneOf` rule whose `params` were `{"values": []}` was
/// stored, published and then refused every value anybody typed — with a
/// message the author wrote for the wrong reason.
///
/// [#722]: https://github.com/sujanto-gaws/kelir/issues/722
pub(crate) const RULE_PARAM_MISSING: &str = "RULE_PARAM_MISSING";

/// The S10.3 `code` a required parameter of the wrong JSON type carries, a
/// `target` that names the rule's own key, and a `regex` rule's `flags` that
/// are present and not a string.
///
/// The second is the same defect in another spelling: a rule comparing a value
/// with itself always holds or never does, whatever was typed. The third is a
/// parameter the three readers cannot agree on ([#735]): submit reads `true` as
/// the flags `"true"` and the browser throws on them.
///
/// [#735]: https://github.com/sujanto-gaws/kelir/issues/735
pub(crate) const RULE_PARAM_INVALID: &str = "RULE_PARAM_INVALID";

/// The S10.3 `code` a `target` naming no data field in the rule's scope
/// carries.
///
/// **The scope is the record the rule is read against at submit**, which is
/// [`super::validation`]'s `scope_target`: the top-level payload, or one row
/// inside a data grid. So a row's rule naming a top-level field is refused here
/// for the reason it would fail there — it looks in the row and finds nothing.
pub(crate) const RULE_TARGET_NOT_FOUND: &str = "RULE_TARGET_NOT_FOUND";

/// A dependency cycle, as the keys that make it up.
///
/// The keys are in *reading* order — `keys[0]`'s expression reads `keys[1]`,
/// and the last one reads `keys[0]` again — so [`Cycle::describe`] can print
/// the loop without the caller having to reconstruct it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cycle {
    pub(crate) keys: Vec<String>,
}

impl Cycle {
    /// The loop as a person reading an error should see it: `a` → `b` → `a`.
    ///
    /// **Closed rather than left open.** A cycle printed as `a` → `b` names two
    /// fields and looks like a chain; repeating the first is what makes it
    /// visibly a loop, and JFSS S12.2 asks an authoring tool to *surface* the
    /// cycle rather than merely to refuse it.
    pub(crate) fn describe(&self) -> String {
        let mut chain: Vec<&str> = self.keys.iter().map(String::as_str).collect();

        if let Some(first) = chain.first().copied() {
            chain.push(first);
        }

        format!("`{}`", chain.join("` → `"))
    }
}

/// Every data key an expression reads in the scope it is written in.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct References {
    keys: BTreeSet<String>,
    /// `{"var": ""}` — the whole record rather than one field of it.
    whole_scope: bool,
}

impl References {
    /// A path read in this scope, as the key it addresses.
    ///
    /// A dotted path reads *into* a value (`address.city`), so the dependency
    /// is on the value's own key and the remainder is a property of whatever
    /// that key holds. An empty path is the whole record.
    fn add_path(&mut self, path: &str) {
        if path.is_empty() {
            self.whole_scope = true;
            return;
        }

        let head = path.split('.').next().unwrap_or(path);

        if !head.is_empty() {
            self.keys.insert(head.to_owned());
        }
    }
}

/// Every key `expression` reads, in the scope `expression` is written in.
///
/// [`visit_paths`] decides what is read in this scope; this keeps each path's
/// head, which is the key a dependency is on.
fn collect_references(expression: &Value, found: &mut References) {
    visit_paths(expression, &mut |path| found.add_path(path));
}

/// The path a `var` operand names: the string itself, or the first element of
/// `[path, default]` when it is a string. Anything else names no path.
pub(crate) fn var_path(operand: &Value) -> Option<&str> {
    match operand {
        Value::String(text) => Some(text),
        // `{"var": ["total", 0]}` — the path with a default beside it.
        Value::Array(items) => items.first().and_then(Value::as_str),
        _ => None,
    }
}

/// The default of a `var`: the second element of an operand opening with a
/// string or a number, the two the engine reads a default beside.
///
/// Evaluated in this scope when the path misses, so a default that is an
/// expression reads what it says. Anything after it is never evaluated, and an
/// array opening with `null` or a boolean takes no default.
pub(crate) fn var_default(operand: &Value) -> Option<&Value> {
    match operand.as_array()?.as_slice() {
        [Value::String(_) | Value::Number(_), default, ..] => Some(default),
        _ => None,
    }
}

/// The operators that evaluate a body against each item of a source.
pub(crate) const ITERATORS: &[&str] = &["map", "filter", "reduce", "all", "some", "none"];

/// The operands of an iterator evaluated in the scope it is written in: its
/// source and, for `reduce`, its initial value. Everything else is its body,
/// or is never evaluated.
///
/// The argument itself is the source in the shorthand, given directly rather
/// than wrapped in a list.
pub(crate) fn iterator_operands<'a>(operator: &str, argument: &'a Value) -> [Option<&'a Value>; 2] {
    match argument.as_array().map(Vec::as_slice) {
        Some([source, _, initial, ..]) if operator == "reduce" => [Some(source), Some(initial)],
        Some([source, ..]) => [Some(source), None],
        _ => [Some(argument), None],
    }
}

/// Whether a `var` operand works its path out as it runs, so that no reader of
/// the definition can say what it reads: an object, or an array opening with an
/// object or an array.
///
/// **The array is not only a computed path.** `[[1], "document.amount"]` is the
/// engine's scope jump: `[1]` is the level to climb, and from a body it is the
/// one way back out to the context. `{"var": 0}`, `null`, `[]` and
/// `[1, "total"]` are none of these, and neither is a path with a default.
fn is_computed_var(operand: &Value) -> bool {
    match operand {
        Value::Object(_) => true,
        Value::Array(items) => matches!(items.first(), Some(Value::Object(_) | Value::Array(_))),
        _ => false,
    }
}

/// `missing` and `missing_some` take *names*, as strings or lists of strings,
/// and the engine evaluates each operand first. So an expression among them is
/// walked: what it reads is read, and what it answers is a name, which only
/// [`reads_computed_path`] can speak to.
///
/// A list inside a list holds names too (`{"missing": [["a", "b"]]}`). The
/// engine stops looking at that depth and this does not, which reads a name
/// nothing would ever ask about, in a shape nobody writes.
fn visit_names<'a, F: FnMut(&'a str)>(argument: &'a Value, visit: &mut F) {
    match argument {
        Value::String(name) => visit(name),
        Value::Array(items) => {
            for item in items {
                visit_names(item, visit);
            }
        }
        other => visit_paths(other, visit),
    }
}

/// Every path `expression` reads **in the scope it is written in**, whole and
/// in the order it reads them: each `var` path with its default, each name
/// `missing` and `missing_some` ask about, and whatever the expressions among
/// their operands read, `missing_some`'s count included. An empty path is given
/// as `""`, the whole scope; a `var` whose operand is not a string names no
/// path and is not given, and neither is anything inside it.
///
/// **The iterator operators are the reason this is a walk and not a search for
/// `var`.** `map`, `filter`, `reduce`, `all`, `some` and `none` evaluate their
/// first argument in the current scope and their body against each *item* of
/// what that produced — so in the registry §6.1 invoice,
/// `{"map": [{"var": "line_items"}, {"*": [{"var": "unit_price"}, …]}]}` reads
/// `line_items` here and `unit_price` in a row. So the first argument is walked
/// and the body is not. **`reduce`'s third argument is walked too**: its
/// initial value is evaluated here, once, before there is an item to address
/// ([#789]), and it is given after the source, the order it is written in.
///
/// **One walk, two readers** ([#706]). The form engine keeps each path's head
/// as a dependency between fields, where a path read into the wrong scope
/// would invent an edge, and an invented edge is an invented cycle: a
/// definition refused at publish for a loop it does not have.
/// `workflow::domain::jwss::condition_path_errors` keeps each whole path and
/// refuses one the workflow engine does not build. Both take the scope rule
/// from here, so they cannot disagree about which operand addresses an
/// element and which addresses the context.
///
/// **A computed `var` stays unseen here on purpose**, and it is not read as the
/// whole scope either, which would invent edges and cycles for every form
/// holding one. A publish refuses the shape through [`reads_computed_path`], a
/// workflow's and a form's alike, and a form already live goes on being walked
/// here at each write, so this walk must not refuse it. **So does a `var` that
/// names no path**, `null`, `[]` or `[null]`, for the same reason: a form's
/// publish refuses it in a `calculate` through [`reads_whole_record`] ([#936],
/// **D-137** B), and a `conditional` holding one is no cycle.
///
/// **Nor does this see what a body reads through its element.** A workflow
/// refuses to hand a body the context
/// (`workflow::domain::jwss::hands_an_iterator_the_context`); a form's
/// record has no path it does not build.
///
/// [#706]: https://github.com/sujanto-gaws/kelir/issues/706
/// [#789]: https://github.com/sujanto-gaws/kelir/issues/789
/// [#936]: https://github.com/sujanto-gaws/kelir/issues/936
pub(crate) fn visit_paths<'a, F: FnMut(&'a str)>(expression: &'a Value, visit: &mut F) {
    match expression {
        Value::Object(map) => {
            for (operator, argument) in map {
                match operator.as_str() {
                    "var" => {
                        if let Some(path) = var_path(argument) {
                            visit(path);
                        }
                        if let Some(default) = var_default(argument) {
                            visit_paths(default, visit);
                        }
                    }
                    "missing" => visit_names(argument, visit),
                    // `{"missing_some": [n, ["a", "b"]]}` — the count, then the
                    // names.
                    "missing_some" => match argument.as_array().map(Vec::as_slice) {
                        Some([count, names, ..]) => {
                            visit_paths(count, visit);
                            visit_names(names, visit);
                        }
                        _ => visit_names(argument, visit),
                    },
                    iterator if ITERATORS.contains(&iterator) => {
                        for operand in iterator_operands(iterator, argument).into_iter().flatten() {
                            visit_paths(operand, visit);
                        }
                    }
                    _ => visit_paths(argument, visit),
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                visit_paths(item, visit);
            }
        }
        _ => {}
    }
}

/// Whether `expression` holds a read no one can name before it runs: a computed
/// `var` ([`is_computed_var`]), or a `missing` or `missing_some` name that is
/// an expression.
///
/// **It enters every body, which [`visit_paths`] does not.** A plain path in a
/// body reads the element, and is the element's business. A computed path is
/// not: the scope jump works at any depth, and nothing in the shape tells a
/// harmless computed path from a jump.
///
/// Two publishes read it, and no save does: a workflow's ([#789], JWSS R-18)
/// and a form's ([`computed_path_errors`]).
///
/// [#789]: https://github.com/sujanto-gaws/kelir/issues/789
pub(crate) fn reads_computed_path(expression: &Value) -> bool {
    match expression {
        Value::Object(map) => map.iter().any(|(operator, argument)| {
            match (operator.as_str(), argument.as_array().map(Vec::as_slice)) {
                ("var", _) => is_computed_var(argument) || reads_computed_path(argument),
                ("missing", _) => is_computed_name(argument),
                ("missing_some", Some([count, names, ..])) => {
                    reads_computed_path(count) || is_computed_name(names)
                }
                _ => reads_computed_path(argument),
            }
        }),
        Value::Array(items) => items.iter().any(reads_computed_path),
        _ => false,
    }
}

/// Whether a `var` operand reads the whole record, as the engine answers it:
/// one naming no path, `null`, `[]` or `[null]` ([#936]'s probe), or one naming
/// the empty path, `""`, `[""]` or `["", X]` ([#941]'s). `[null, X]` is not
/// one: the engine answers `null` for it and takes no default. `["", X]` is:
/// the empty path never misses, so its default is not taken.
///
/// **The empty path is also an edge** ([`References::add_path`]), so on a data
/// field it is the self-loop a save refuses as a cycle, and a publish, which
/// runs this check over a valid definition only, never reaches it there. On a
/// component that is no node of the graph, a display or a layout, it is no
/// edge, and this is what refuses it (**D-147** A).
///
/// [#936]: https://github.com/sujanto-gaws/kelir/issues/936
/// [#941]: https://github.com/sujanto-gaws/kelir/issues/941
fn is_whole_record_var(operand: &Value) -> bool {
    match operand {
        Value::Null => true,
        Value::Array(items) if matches!(items.as_slice(), [] | [Value::Null]) => true,
        _ => var_path(operand) == Some(""),
    }
}

/// Whether `expression` reads the whole record through a `var`
/// ([`is_whole_record_var`]), **in the scope it is written in**: the scope
/// rule of [`visit_paths`], which gives such a `var` no path, or the empty
/// one, and so no edge but on a data field. A `var`'s default, an iterator's source and `reduce`'s initial value
/// are read; an iterator's body is not, because there the same `var` is the
/// element.
///
/// A form's publish reads it over a `calculate` only ([`computed_path_errors`],
/// **D-137 B**). It is not [`reads_computed_path`], which a workflow's publish
/// reads too.
fn reads_whole_record(expression: &Value) -> bool {
    match expression {
        Value::Object(map) => map
            .iter()
            .any(|(operator, argument)| match operator.as_str() {
                "var" => {
                    is_whole_record_var(argument)
                        || var_default(argument).is_some_and(reads_whole_record)
                }
                iterator if ITERATORS.contains(&iterator) => iterator_operands(iterator, argument)
                    .into_iter()
                    .flatten()
                    .any(reads_whole_record),
                _ => reads_whole_record(argument),
            }),
        Value::Array(items) => items.iter().any(reads_whole_record),
        _ => false,
    }
}

/// Whether a `missing` or `missing_some` operand holds an expression where a
/// name goes, however deep in lists. [`visit_names`]'s shape.
fn is_computed_name(argument: &Value) -> bool {
    match argument {
        Value::Object(_) => true,
        Value::Array(items) => items.iter().any(is_computed_name),
        _ => false,
    }
}

/// One data component of a scope, with its rules resolved.
struct Entry<'a> {
    component: &'a Value,
    key: &'a str,
    /// Where the component sits in the definition — `definition.components.3`.
    path: String,
    /// What its `calculate` reads. Decides this field's own value, so a
    /// self-reference here is a cycle.
    calculate_reads: Option<References>,
    /// What its `conditional.logic` reads. Decides whether the field is
    /// *stored*, and it is evaluated against the complete payload (S10.2), so a
    /// self-reference here is legal and ordinary.
    conditional_reads: Option<References>,
}

/// One record's data components, flattened out of their layout containers, in
/// the order the definition declares them (JFSS §4.3.1).
///
/// **Layout containers are transparent and repeaters are not.** A field inside
/// a fieldset writes into the same record as its neighbours, so it belongs to
/// this graph; a field inside a datagrid row writes into the row, so it belongs
/// to that row's. That asymmetry is [`super::jfss::container_children_at`] and
/// [`super::jfss::row_template`], and it is the same line
/// [`super::super::service::evaluation`] walks — one definition of *child*, in
/// one place, because two would let a rule mean one thing per traversal.
pub(crate) struct ScopeCatalogue<'a> {
    entries: Vec<Entry<'a>>,
}

impl<'a> ScopeCatalogue<'a> {
    /// The catalogue of one scope, at the component path `path` prefixes.
    pub(crate) fn of(components: &[&'a Value], path: &str) -> Self {
        let mut entries = Vec::new();

        flatten(components, path, &mut entries);
        Self { entries }
    }

    /// The order this scope's components must be evaluated in, or the cycle
    /// that makes an order impossible.
    ///
    /// **Every data component is ordered, not only the calculated ones.** A
    /// repeater is a node here because evaluating it means evaluating its rows,
    /// and a grand total that reads `line_items` has to run after those rows —
    /// which is a dependency between a calculated field and a component that
    /// carries no `calculate` at all.
    ///
    /// Ties break on declaration order, so a definition whose author already
    /// wrote it in dependency order gets its own order back rather than a
    /// permutation of it.
    pub(crate) fn order(&self) -> Result<Vec<&'a Value>, Cycle> {
        let graph = self.graph();

        graph
            .topological()
            .map(|order| {
                order
                    .into_iter()
                    .map(|at| self.entries[at].component)
                    .collect()
            })
            .map_err(|cycle| Cycle {
                keys: cycle
                    .into_iter()
                    .map(|at| self.entries[at].key.to_owned())
                    .collect(),
            })
    }

    /// The dependency edges this scope's expressions declare.
    fn graph(&self) -> Graph {
        let mut index: HashMap<&str, usize> = HashMap::new();

        for (at, entry) in self.entries.iter().enumerate() {
            // First declaration wins. A scope with two components on one key is
            // a definition defect of its own, and resolving the reference to
            // the later one would silently change which expression an edge is
            // about.
            index.entry(entry.key).or_insert(at);
        }

        let mut graph = Graph::of(self.entries.len());

        for (at, entry) in self.entries.iter().enumerate() {
            // `calculate` decides the field's own value: reading itself is a
            // loop with one node in it, and it is the shape a fixed point could
            // only ever report as "did not settle".
            if let Some(reads) = &entry.calculate_reads {
                add_edges(&mut graph, &index, self.entries.len(), reads, at, true);
            }

            // `conditional` decides whether the value is stored, against the
            // complete payload S10.2 snapshots before anything is discarded —
            // so a component whose visibility reads its own value is ordinary
            // (`{"!!": {"var": "notes"}}`) and must not be refused as a cycle.
            if let Some(reads) = &entry.conditional_reads {
                add_edges(&mut graph, &index, self.entries.len(), reads, at, false);
            }
        }

        graph
    }
}

/// The edges one property's references contribute to `dependent`.
///
/// `self_edge` is whether a reference to `dependent`'s own key counts — see
/// [`ScopeCatalogue::graph`], which is where the difference between the two
/// properties is argued.
fn add_edges(
    graph: &mut Graph,
    index: &HashMap<&str, usize>,
    nodes: usize,
    reads: &References,
    dependent: usize,
    self_edge: bool,
) {
    if reads.whole_scope {
        // `{"var": ""}` is the whole record, which is every key in it. Exotic,
        // and left as an edge rather than as a blind spot: a `calculate` that
        // reads the record it is *part of* is genuinely self-referential, and
        // saying so is better than an order that quietly picks one.
        for dependency in 0..nodes {
            if self_edge || dependency != dependent {
                graph.depends(dependent, dependency);
            }
        }

        return;
    }

    for key in &reads.keys {
        let Some(&dependency) = index.get(key.as_str()) else {
            // A `var` naming no component of this scope. Not an error here:
            // JFSS S12.4 resolves a missing key to null, and a `conditional`
            // reading a key from a scope it cannot see is a definition problem
            // the meta-schema and the submit path already speak to.
            continue;
        };

        if self_edge || dependency != dependent {
            graph.depends(dependent, dependency);
        }
    }
}

/// A directed graph over one scope's components, as *depends on* edges.
struct Graph {
    /// `dependencies[i]` — the nodes `i` must run after.
    dependencies: Vec<BTreeSet<usize>>,
    /// `dependents[j]` — the nodes that must run after `j`. The same edges,
    /// indexed the other way, because Kahn's algorithm walks both directions.
    dependents: Vec<BTreeSet<usize>>,
}

impl Graph {
    fn of(nodes: usize) -> Self {
        Self {
            dependencies: vec![BTreeSet::new(); nodes],
            dependents: vec![BTreeSet::new(); nodes],
        }
    }

    fn depends(&mut self, dependent: usize, dependency: usize) {
        self.dependencies[dependent].insert(dependency);
        self.dependents[dependency].insert(dependent);
    }

    /// Kahn's algorithm, taking the lowest-numbered ready node each time.
    ///
    /// Lowest-numbered rather than any ready node, so the answer is a function
    /// of the definition and not of a hash order — two runs of the same
    /// definition produce the same payload, which is a property the
    /// Tamper-Proof Pattern needs and a `HashSet` would quietly remove.
    fn topological(&self) -> Result<Vec<usize>, Vec<usize>> {
        let nodes = self.dependencies.len();
        let mut remaining: Vec<usize> = self.dependencies.iter().map(BTreeSet::len).collect();
        let mut ready: BTreeSet<usize> = (0..nodes).filter(|&at| remaining[at] == 0).collect();
        let mut order = Vec::with_capacity(nodes);

        while let Some(&at) = ready.iter().next() {
            ready.remove(&at);
            order.push(at);

            for &dependent in &self.dependents[at] {
                remaining[dependent] -= 1;

                if remaining[dependent] == 0 {
                    ready.insert(dependent);
                }
            }
        }

        if order.len() == nodes {
            Ok(order)
        } else {
            Err(self.cycle(&remaining))
        }
    }

    /// One cycle among the nodes Kahn could not place.
    ///
    /// **Every node left over still has an unplaced dependency** — that is what
    /// being left over means — so following dependencies from any of them
    /// cannot run out, and the first node met twice closes a loop. Following a
    /// dependency is following a `var` reference, so the path comes out in
    /// reading order and [`Cycle::describe`] prints it as `a` → `b` → `a`
    /// without reversing anything.
    fn cycle(&self, remaining: &[usize]) -> Vec<usize> {
        let Some(start) = remaining.iter().position(|&degree| degree > 0) else {
            return Vec::new();
        };

        let mut seen_at: HashMap<usize, usize> = HashMap::new();
        let mut path = Vec::new();
        let mut node = start;

        loop {
            if let Some(&at) = seen_at.get(&node) {
                return path.split_off(at);
            }

            seen_at.insert(node, path.len());
            path.push(node);

            match self.dependencies[node]
                .iter()
                .copied()
                .find(|&next| remaining[next] > 0)
            {
                Some(next) => node = next,
                // Unreachable while `remaining` is Kahn's own leftover count,
                // and answering with the path rather than panicking keeps a
                // future caller's mistake a poor message instead of a 500.
                None => return path,
            }
        }
    }
}

/// One scope's data components, layout containers walked through.
fn flatten<'a>(components: &[&'a Value], path: &str, entries: &mut Vec<Entry<'a>>) {
    for (index, component) in components.iter().enumerate() {
        let here = if path.is_empty() {
            index.to_string()
        } else {
            format!("{path}.{index}")
        };

        flatten_one(component, &here, entries);
    }
}

fn flatten_one<'a>(component: &'a Value, here: &str, entries: &mut Vec<Entry<'a>>) {
    if role_of(component) == Some("layout") {
        for (child, child_path) in container_children_at(component, here) {
            flatten_one(child, &child_path, entries);
        }

        return;
    }

    let Some(key) = data_key(component) else {
        return;
    };

    entries.push(Entry {
        component,
        key,
        path: here.to_owned(),
        calculate_reads: component.get("calculate").map(references),
        conditional_reads: component
            .get("conditional")
            .and_then(|conditional| conditional.get("logic"))
            .map(references),
    });
}

fn references(expression: &Value) -> References {
    let mut found = References::default();

    collect_references(expression, &mut found);
    found
}

/// The order one scope's components must be evaluated in (JFSS §9.2).
///
/// The runtime half of this module, and the one
/// [`super::super::service::evaluation`] calls on every write. It asks the same
/// question the publish gate asks, of the same graph, so a definition that was
/// refused at publish cannot be evaluated in some other order at submit.
pub(crate) fn evaluation_order<'a>(components: &[&'a Value]) -> Result<Vec<&'a Value>, Cycle> {
    ScopeCatalogue::of(components, "").order()
}

/// Every problem the rule engine can see in a definition before it is stored.
///
/// **Refused where it is written, not where it is filled in.** A form is
/// authored once and submitted thousands of times, and every failure here is
/// one nothing the person filling it in can do anything about: a rule name no
/// registry defines, an operator the registry forbids, a pair of fields that
/// compute from each other. JFSS S12.2 makes the last of those *invalid* rather
/// than merely awkward, and asks an authoring tool to surface it.
pub(crate) fn definition_errors(definition: &Value) -> Vec<ValidationDetail> {
    let Some(components) = definition.get("components").and_then(Value::as_array) else {
        // Not a JFSS document at all, which the meta-schema is the one to say
        // so — reporting a missing graph beside it would be this module
        // answering a question it was not asked.
        return Vec::new();
    };

    let mut details = Vec::new();
    let components: Vec<&Value> = components.iter().collect();

    check_scope(&components, "definition.components", &mut details);

    for (index, component) in components.iter().enumerate() {
        check_role_operators(
            component,
            &format!("definition.components.{index}"),
            &mut details,
        );
    }

    details
}

/// The operators of every component the catalogue does not hold, against the
/// same two registries ([#948], **D-149** A).
///
/// **A regression closed.** Until #344 the operator walk read every
/// component's `calculate` and `conditional.logic`, whatever its role; moved
/// onto [`ScopeCatalogue`], it read `data` components only, and a display's
/// `calculate` or a layout's `conditional` stored any operator at all. The
/// server evaluates a non-data `conditional` at every write
/// ([`super::super::service::evaluation`]), with an evaluator that has no
/// allow-list, so the registry is the only gate it has.
///
/// **Separate from the catalogue, as [`check_computed_paths`] is.** A display
/// or a layout is no node of the graph and joins no scope, so the catalogue
/// stays `data` only and the order is untouched. It walks the components
/// themselves, with the one definition of *child* the catalogue uses,
/// [`container_children_at`] and [`row_template`], so every §4.3.1 position
/// is reached: a panel, a slot, a row template.
///
/// **A `data` component is the catalogue's**, through [`check_operator_sets`],
/// so it is passed over here and told once. Its row template is still walked,
/// for the displays and layouts in it.
///
/// [#948]: https://github.com/sujanto-gaws/kelir/issues/948
fn check_role_operators(component: &Value, here: &str, details: &mut Vec<ValidationDetail>) {
    match role_of(component) {
        Some("data") => {}
        // A container's own expressions; its children are walked below.
        Some("layout") => check_expression_operators(component, here, details),
        // A display, an action, and a role the meta-schema refuses beside this.
        _ => check_expression_operators(component, here, details),
    }

    for (child, child_path) in container_children_at(component, here) {
        check_role_operators(child, &child_path, details);
    }

    for (index, row) in row_template(component).into_iter().flatten().enumerate() {
        check_role_operators(row, &format!("{here}.components.{index}"), details);
    }
}

/// One scope: its catalogue, its rule names, its order — then its rows.
fn check_scope(components: &[&Value], path: &str, details: &mut Vec<ValidationDetail>) {
    let catalogue = ScopeCatalogue::of(components, path);
    let scope_keys: BTreeSet<&str> = catalogue.entries.iter().map(|entry| entry.key).collect();

    for entry in &catalogue.entries {
        check_rule_names(entry, details);
        check_rule_params(entry, &scope_keys, details);
        check_operator_sets(entry, details);
        check_patterns(entry, details);
    }

    if let Err(cycle) = catalogue.order() {
        // Reported against the first component on the loop rather than against
        // the definition as a whole: a builder highlights a path, and
        // `definition` highlights the document.
        let path = catalogue
            .entries
            .iter()
            .find(|entry| cycle.keys.first().is_some_and(|key| key == entry.key))
            .map_or_else(|| path.to_owned(), |entry| entry.path.clone());

        details.push(ValidationDetail::new(
            path,
            "cycle",
            CALCULATION_CYCLE,
            format!(
                "these fields compute from one another in a loop — {} — so there is no order \
                 in which they can be evaluated; JFSS S12.2 makes such a definition invalid",
                cycle.describe()
            ),
        ));
    }

    // A row template is its own record and therefore its own graph (§4.3.1).
    for entry in &catalogue.entries {
        if let Some(template) = row_template(entry.component) {
            let rows: Vec<&Value> = template.iter().collect();

            check_scope(&rows, &format!("{}.components", entry.path), details);
        }
    }
}

/// What a refusal of a computed path says. It names no path: not knowing the
/// path is the fault. The workflow's sentence, less what only a workflow has.
///
/// **It claims no loop** ([#947]), as [`WHOLE_RECORD_MESSAGE`] claims none
/// (#941, **D-147** A). The same refusal reaches a display's `calculate` and a
/// layout's `conditional.logic`, which are no node of the graph, so neither the
/// evaluation order nor a loop runs through them. What is true on every role is
/// that a publish cannot see what the expression reads.
///
/// [#947]: https://github.com/sujanto-gaws/kelir/issues/947
const COMPUTED_PATH_MESSAGE: &str = "A `var`, `missing` or `missing_some` in this expression \
     works out the path it reads as it runs, or climbs out of its scope to read it, so a publish \
     cannot see what it reads. Write each path as a string, with any default beside it; an \
     iterator's body reads only its element (JFSS S12.2).";

/// What a refusal of a `calculate` reading the whole record says ([#936],
/// **D-137 B**). It names no path: there is none, and the fault is the fields
/// it depends on going unnamed, not a path worked out as it runs.
///
/// **It claims no loop** ([#941], **D-147** A). The same refusal reaches a
/// display and a layout, which hold no value and are no node of the graph, so
/// no loop can run through them. What is true on every role is that a publish
/// cannot see which fields the read depends on.
///
/// [#936]: https://github.com/sujanto-gaws/kelir/issues/936
/// [#941]: https://github.com/sujanto-gaws/kelir/issues/941
const WHOLE_RECORD_MESSAGE: &str = "A `var` in this `calculate` names no field, so it reads the \
     whole record, and a publish cannot see which fields it depends on. Name each field it needs \
     as a path of its own (JFSS S12.2).";

/// Every `calculate` and `conditional.logic` that reads a path no reader of the
/// definition can name ([#822], **D-135**): [`reads_computed_path`] over every
/// component of every role, one detail per expression, in document order: a
/// component's `calculate`, its `conditional.logic`, then what it holds.
///
/// **And every `calculate` that reads the whole record** ([#936], **D-137 B**):
/// [`reads_whole_record`], with the same code and its own message, on every
/// role ([#941], **D-147** A: `""` too, which on a data field a save has
/// already refused as a cycle). That read names no field, so nothing orders
/// the component against what it reads. A
/// `conditional` doing it is no cycle and is not read for it. Per expression
/// the computed shape is checked first, so one holding both gets one detail.
///
/// **A publish's check and no one else's**, which is why it is not in
/// [`definition_errors`]: that one runs at each save too, and a draft may hold
/// this shape until it goes live. Nor is it in [`visit_paths`], which
/// [`evaluation_order`] walks at each write of a form already published. A form
/// that went live with the shape keeps working, and its next revision meets
/// this. It reads the definition the publish locked, so a save cannot land
/// between this check and the write that makes it live.
///
/// **Not over [`ScopeCatalogue`], which holds data components.** A layout's or a
/// display's `conditional` has no edge in any graph, but it is evaluated at each
/// write, and a hidden layout discards what is under it. So this walks the
/// components themselves, with the one definition of *child* the catalogue
/// uses, [`container_children_at`] and [`row_template`].
///
/// **Pure**: it reads the definition and nothing else.
///
/// [#822]: https://github.com/sujanto-gaws/kelir/issues/822
/// [#936]: https://github.com/sujanto-gaws/kelir/issues/936
/// [#941]: https://github.com/sujanto-gaws/kelir/issues/941
pub(crate) fn computed_path_errors(definition: &Value) -> Vec<ValidationDetail> {
    let Some(components) = definition.get("components").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut details = Vec::new();

    for (index, component) in components.iter().enumerate() {
        let here = format!("definition.components.{index}");

        check_computed_paths(component, &here, &mut details);
    }

    details
}

/// One component's own expressions, then its children and its rows.
fn check_computed_paths(component: &Value, here: &str, details: &mut Vec<ValidationDetail>) {
    let calculate = component.get("calculate");
    let logic = component
        .get("conditional")
        .and_then(|conditional| conditional.get("logic"));

    for (property, expression) in [("calculate", calculate), ("conditional.logic", logic)] {
        let Some(expression) = expression else {
            continue;
        };

        // The computed shape first, so an expression holding both is told the
        // computed message once. A `conditional` reading the whole record is
        // no cycle, so only a `calculate` is read for it (D-137 B).
        let message = if reads_computed_path(expression) {
            COMPUTED_PATH_MESSAGE
        } else if property == "calculate" && reads_whole_record(expression) {
            WHOLE_RECORD_MESSAGE
        } else {
            continue;
        };

        details.push(ValidationDetail::new(
            format!("{here}.{property}"),
            "expressionPath",
            EXPRESSION_PATH_COMPUTED,
            message,
        ));
    }

    for (child, child_path) in container_children_at(component, here) {
        check_computed_paths(child, &child_path, details);
    }

    for (index, row) in row_template(component).into_iter().flatten().enumerate() {
        check_computed_paths(row, &format!("{here}.components.{index}"), details);
    }
}

/// The `rules[].rule` names one component declares, against the Validation Rule
/// Registry.
///
/// **The same membership question [`super::validation`] asks at submit, asked
/// at publish instead.** It was already a refusal — S8.1.1 makes an unknown
/// rule an error rather than a skipped arm — but it was raised against the
/// person filling in the form, who cannot fix a definition, after the form had
/// been published and filled in. The catalogue is the layer that can ask it
/// earlier, and this is the whole of what asking earlier costs.
fn check_rule_names(entry: &Entry<'_>, details: &mut Vec<ValidationDetail>) {
    let rules = entry
        .component
        .get("rules")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    for (index, rule) in rules.iter().enumerate() {
        let name = rule.get("rule").and_then(Value::as_str).unwrap_or_default();

        if is_registered(name) {
            continue;
        }

        details.push(ValidationDetail::new(
            format!("{}.rules.{index}", entry.path),
            "rule",
            RULE_NOT_REGISTERED,
            format!(
                "`{name}` is not a rule in the JFSS Validation Rule Registry, so `{}` cannot \
                 be checked against it — adding a rule is registry §4, not a branch in a \
                 validator",
                entry.key
            ),
        ));
    }
}

/// What a required parameter has to hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParamKind {
    /// A non-empty string naming a data key in the rule's scope, not its own.
    FieldKey,
    /// A non-empty string.
    Text,
    /// A non-empty array. Its elements are not read: a list of anything is a
    /// list the rule can compare against.
    List,
}

impl ParamKind {
    /// Whether `value` is the JSON type this kind is spelled in.
    fn holds(self, value: &Value) -> bool {
        match self {
            Self::FieldKey | Self::Text => value.is_string(),
            Self::List => value.is_array(),
        }
    }

    fn wanted(self) -> &'static str {
        match self {
            Self::FieldKey => "a string naming a field",
            Self::Text => "a string",
            Self::List => "a list",
        }
    }
}

/// What a rule does at submit when its required parameter says nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EmptyVerdict {
    AcceptsEvery,
    RefusesEvery,
}

impl EmptyVerdict {
    fn says(self) -> &'static str {
        match self {
            Self::AcceptsEvery => "accepts every value",
            Self::RefusesEvery => "refuses every value",
        }
    }

    /// A `target` that is the rule's own key does the reverse of an empty one:
    /// `matchesField` compares a value with itself and always holds, where an
    /// empty target compares it with an absent field and never does.
    fn reversed(self) -> Self {
        match self {
            Self::AcceptsEvery => Self::RefusesEvery,
            Self::RefusesEvery => Self::AcceptsEvery,
        }
    }
}

/// One rule's required parameter.
struct RequiredParam {
    rule: &'static str,
    param: &'static str,
    kind: ParamKind,
    empty: EmptyVerdict,
}

/// The parameter each rule cannot work without — the [Validation Rule
/// Registry](../../../../../docs/schema/JFSS%20Validation%20Rule%20Registry.md)
/// §3.1, as one table.
///
/// **Only the five rules whose parameter decides the verdict.** `regex`'s
/// `flags` is optional, and the §3.2 and §3.3 rules take nothing this backend
/// reads. **The builder carries a mirror**: `REQUIRED_PARAMS` in
/// `kelir-frontend/src/features/admin/form-builder/propertyEdits.ts` seeds
/// these shapes empty and flags them until they are filled, so a rule added
/// here is a rule added there.
const REQUIRED_PARAMS: &[RequiredParam] = &[
    RequiredParam {
        rule: "matchesField",
        param: "target",
        kind: ParamKind::FieldKey,
        empty: EmptyVerdict::RefusesEvery,
    },
    RequiredParam {
        rule: "notMatchesField",
        param: "target",
        kind: ParamKind::FieldKey,
        empty: EmptyVerdict::AcceptsEvery,
    },
    RequiredParam {
        rule: "regex",
        param: "pattern",
        kind: ParamKind::Text,
        empty: EmptyVerdict::AcceptsEvery,
    },
    RequiredParam {
        rule: "oneOf",
        param: "values",
        kind: ParamKind::List,
        empty: EmptyVerdict::RefusesEvery,
    },
    RequiredParam {
        rule: "notOneOf",
        param: "values",
        kind: ParamKind::List,
        empty: EmptyVerdict::AcceptsEvery,
    },
];

/// The required parameter of every rule one component declares, against the
/// scope the rule is read in.
///
/// **Not a shape question, so not the meta-schema's.** `advancedRule.params` is
/// any object, and could not be anything narrower without one `if` per rule
/// name; nor could it say that a `target` is a key *in this record*. So the
/// meta-schema answers for `params` being there and being an object, and this
/// answers for what is in it — a rule with no `params`, or with an unregistered
/// name, is left to the check that already reports it rather than told twice.
///
/// `scope_keys` is the catalogue's keys, which are the keys
/// [`super::validation`]'s `scope_target` looks a target up in at submit.
fn check_rule_params(
    entry: &Entry<'_>,
    scope_keys: &BTreeSet<&str>,
    details: &mut Vec<ValidationDetail>,
) {
    let rules = entry
        .component
        .get("rules")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    for (index, rule) in rules.iter().enumerate() {
        let name = rule.get("rule").and_then(Value::as_str).unwrap_or_default();
        let (Some(required), Some(params)) = (
            REQUIRED_PARAMS
                .iter()
                .find(|required| required.rule == name),
            rule.get("params").and_then(Value::as_object),
        ) else {
            continue;
        };

        let param = required.param;
        let key = entry.key;
        let empty = required.empty.says();
        let path = format!("{}.rules.{index}.params.{param}", entry.path);
        let mut report = |code: &str, message: String| {
            details.push(ValidationDetail::new(path.clone(), name, code, message));
        };

        match params.get(param) {
            None => report(
                RULE_PARAM_MISSING,
                format!(
                    "`{key}`'s `{name}` rule has no `{param}`, so at submit it {empty}; \
                     `{param}` must be {} and not empty",
                    required.kind.wanted()
                ),
            ),
            Some(value) if !required.kind.holds(value) => report(
                RULE_PARAM_INVALID,
                format!(
                    "`{key}`'s `{name}` rule has a `{param}` that is {} rather than {}",
                    json_kind(value),
                    required.kind.wanted()
                ),
            ),
            Some(value)
                if value.as_str() == Some("") || value.as_array().is_some_and(Vec::is_empty) =>
            {
                report(
                    RULE_PARAM_MISSING,
                    format!(
                        "`{key}`'s `{name}` rule has an empty `{param}`, so at submit it {empty}"
                    ),
                );
            }
            Some(Value::String(target))
                if required.kind == ParamKind::FieldKey && target == key =>
            {
                report(
                    RULE_PARAM_INVALID,
                    format!(
                        "`{key}`'s `{name}` rule names `{key}` itself as its `target`, so at \
                         submit it compares the value with itself and {}",
                        required.empty.reversed().says()
                    ),
                );
            }
            Some(Value::String(target))
                if required.kind == ParamKind::FieldKey
                    && !scope_keys.contains(target.as_str()) =>
            {
                report(
                    RULE_TARGET_NOT_FOUND,
                    format!(
                        "`{key}`'s `{name}` rule names `{target}` as its `target`, and no field \
                         in the record it is checked against has that key, so at submit it \
                         {empty}. A rule inside a data grid's row reads that row's fields; any \
                         other rule reads the form's top-level fields"
                    ),
                );
            }
            Some(_) => {}
        }

        if name == "regex" {
            check_regex_flags(entry, index, params, details);
        }
    }
}

/// A `regex` rule's optional `flags`, which must be a string when present
/// ([#735]) and hold only `i`, `m` and `s`, each at most once ([#944]).
///
/// **Refused rather than read, because no reading gives one verdict.** Submit
/// reads a non-string as its JavaScript string (`js_string`), so `true` is the
/// flags `"true"`, of which `compile_pattern` honours none; the browser's
/// `new RegExp(pattern, "true")` throws on the letters and refuses. **A string
/// is the same defect** whenever it holds anything else: `compile_pattern`
/// honours `i`, `m` and `s` and drops the rest, while the browser throws on a
/// letter it does not know or one given twice, and reads `u`, `v` and `y` as
/// changing the match. `g` and `d` are refused with them, so the rule is the
/// three letters and nothing to remember besides. Saving any of these would
/// store a rule the server and the browser decide differently. An absent
/// `flags` and `""` are no flags on every side, and store.
///
/// [#735]: https://github.com/sujanto-gaws/kelir/issues/735
/// [#944]: https://github.com/sujanto-gaws/kelir/issues/944
fn check_regex_flags(
    entry: &Entry<'_>,
    index: usize,
    params: &serde_json::Map<String, Value>,
    details: &mut Vec<ValidationDetail>,
) {
    let Some(flags) = params.get("flags") else {
        return;
    };

    let key = entry.key;
    let message = match flags {
        Value::String(letters) => {
            let FlagsDefects { foreign, repeated } = flags_defects(letters);
            let mut faults = Vec::new();
            if !foreign.is_empty() {
                faults.push(format!(
                    "holding {} outside `i`, `m` and `s`",
                    named_characters(&foreign)
                ));
            }
            if !repeated.is_empty() {
                faults.push(format!(
                    "giving {} more than once",
                    named_characters(&repeated)
                ));
            }
            if faults.is_empty() {
                return;
            }
            format!(
                "`{key}`'s `regex` rule has the `flags` {letters:?}, {}, which the server and the \
                 browser would read differently at submit; use only the letters i, m and s, each \
                 once, or leave `flags` out",
                faults.join(" and ")
            )
        }
        _ => format!(
            "`{key}`'s `regex` rule has `flags` that are {} rather than a string, which the \
             server and the browser would read differently at submit; give a string of the \
             letters `i`, `m` and `s`, or leave `flags` out",
            json_kind(flags)
        ),
    };

    details.push(ValidationDetail::new(
        format!("{}.rules.{index}.params.flags", entry.path),
        "regex",
        RULE_PARAM_INVALID,
        message,
    ));
}

/// What a string `flags` holds that the two sides cannot read alike, each
/// character named once, in the order first met ([#944]).
///
/// [#944]: https://github.com/sujanto-gaws/kelir/issues/944
#[derive(Debug, Default, PartialEq, Eq)]
struct FlagsDefects {
    /// Every character other than `i`, `m` and `s`.
    foreign: Vec<char>,
    /// Every one of `i`, `m` and `s` given more than once.
    repeated: Vec<char>,
}

fn flags_defects(flags: &str) -> FlagsDefects {
    let mut defects = FlagsDefects::default();
    let mut seen = Vec::new();

    for letter in flags.chars() {
        if !matches!(letter, 'i' | 'm' | 's') {
            if !defects.foreign.contains(&letter) {
                defects.foreign.push(letter);
            }
        } else if seen.contains(&letter) {
            if !defects.repeated.contains(&letter) {
                defects.repeated.push(letter);
            }
        } else {
            seen.push(letter);
        }
    }
    defects
}

/// Whether a string `flags` stores: `i`, `m` and `s` only, each at most once.
fn flags_store(flags: &str) -> bool {
    flags_defects(flags) == FlagsDefects::default()
}

/// Characters as a message names them, quoted so that a space or a non-ASCII
/// letter shows: `'u'`, `'u' and 'g'`, `'u', 'g' and ' '`.
fn named_characters(characters: &[char]) -> String {
    let quoted: Vec<String> = characters
        .iter()
        .map(|character| format!("{character:?}"))
        .collect();
    match quoted.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// A JSON value's type, as a message names it.
fn json_kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

/// Every pattern one component carries, against what this backend can honour.
///
/// **Two places declare one, and both are checked here.** §5's `validation.pattern`
/// keyword and the registry's `regex` rule are evaluated by the same
/// `matches_pattern` at submit, so they fail the same way and are refused
/// together rather than in two checks that could drift apart.
///
/// **The `regex` rule's `flags` are read, because they change what compiles.**
/// A pattern is built here exactly as it will be built at submit, which is what
/// makes this check a promise rather than an approximation. **That holds for
/// a `flags` that stores only**: one present and not a string, or a string
/// holding anything but `i`, `m` and `s` once each, is
/// [`check_regex_flags`]'s refusal, and its pattern is not judged here under
/// flags nobody can read the same way ([#735], [#944]).
///
/// **An empty `validation.pattern` is refused** ([#736]). It compiles, and an
/// empty expression matches every value, so the keyword would accept anything
/// at submit. It is `RULE_PARAM_MISSING`, the code an empty `regex` rule
/// pattern carries, and is not judged as a pattern too. A non-string keyword
/// is the meta-schema's, which types it.
///
/// **A rule's `scope` is not read.** The server skips a `client`-scoped rule at
/// submit, and the browser still runs it, so a shape the browser backtracks on
/// is refused there too ([#604](https://github.com/sujanto-gaws/kelir/issues/604)).
///
/// [#735]: https://github.com/sujanto-gaws/kelir/issues/735
/// [#736]: https://github.com/sujanto-gaws/kelir/issues/736
/// [#944]: https://github.com/sujanto-gaws/kelir/issues/944
fn check_patterns(entry: &Entry<'_>, details: &mut Vec<ValidationDetail>) {
    if let Some(pattern) = entry
        .component
        .get("validation")
        .and_then(|validation| validation.get("pattern"))
        .and_then(Value::as_str)
    {
        if pattern.is_empty() {
            let key = entry.key;
            details.push(ValidationDetail::new(
                format!("{}.validation.pattern", entry.path),
                "pattern",
                RULE_PARAM_MISSING,
                format!(
                    "`{key}`'s `validation.pattern` is empty, so at submit it accepts every \
                     value; give a pattern, or leave the keyword out"
                ),
            ));
        } else {
            refuse(
                pattern,
                "",
                format!("{}.validation.pattern", entry.path),
                "pattern",
                entry.key,
                details,
            );
        }
    }

    let rules = entry
        .component
        .get("rules")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    for (index, rule) in rules.iter().enumerate() {
        if rule.get("rule").and_then(Value::as_str) != Some("regex") {
            continue;
        }

        let params = rule.get("params");
        let Some(pattern) = params
            .and_then(|params| params.get("pattern"))
            .and_then(Value::as_str)
            .filter(|pattern| !pattern.is_empty())
        else {
            // A missing, empty or non-string pattern is [`check_rule_params`]'s
            // to report. The meta-schema does not: `advancedRule.params` is any
            // object. And an empty pattern compiles, so judging it here too
            // would either say nothing or say the same defect twice.
            continue;
        };

        let flags = match params.and_then(|params| params.get("flags")) {
            None => "",
            Some(Value::String(flags)) if flags_store(flags) => flags.as_str(),
            // [`check_regex_flags`]'s refusal, and the only one: a pattern
            // judged under flags read as none, or under `i`, `m` and `s` with
            // the rest dropped, would be judged under flags the browser does
            // not use.
            Some(_) => continue,
        };

        refuse(
            pattern,
            flags,
            format!("{}.rules.{index}.params.pattern", entry.path),
            "regex",
            entry.key,
            details,
        );
    }
}

/// One pattern's refusal, as the detail an author reads.
fn refuse(
    pattern: &str,
    flags: &str,
    path: String,
    rule: &str,
    key: &str,
    details: &mut Vec<ValidationDetail>,
) {
    let Some(refusal) = refuse_pattern(pattern, flags) else {
        return;
    };

    let (code, message) = match refusal {
        PatternRefusal::Uncompilable { reason } => (
            PATTERN_NOT_COMPILABLE,
            format!(
                "`{key}`'s pattern `{pattern}` is not one this backend can compile — {reason}. \
                 Kelir patterns carry no lookahead and no backreferences; a rule stored with one \
                 would reject every value rather than the wrong ones, because a pattern that \
                 cannot be applied has not been satisfied"
            ),
        ),
        PatternRefusal::Divergent(construct) => {
            let (code, reason) = divergence_reason(&construct);
            (
                code,
                format!(
                    "`{key}`'s pattern `{pattern}` uses a construct this backend and the browser \
                     read differently, so the two would decide the same input opposite ways with \
                     nothing raised on either side. {reason}"
                ),
            )
        }
        PatternRefusal::Backtracking(shape) => (
            PATTERN_BACKTRACKING_SHAPE,
            format!(
                "`{key}`'s pattern `{pattern}` {}",
                backtracking_reason(shape)
            ),
        ),
    };

    details.push(ValidationDetail::new(path, rule, code, message));
}

/// The sentence a backtracking shape earns, after the pattern it names.
///
/// **It names the shape found and claims nothing about what the check
/// accepts** (retrospective 17's second action, D-88's stopping rule). The
/// rewrite each arm offers matches the values of the example it is given
/// for, and the limit says what that is not: a claim about how long any
/// pattern takes a browser.
fn backtracking_reason(shape: BacktrackingShape) -> String {
    /// What the refusal does not promise, said once.
    const SHAPE_LIMIT: &str = "This check refuses this shape and says nothing about any \
         other pattern: one it accepts is one it does not name, and a browser may still take \
         exponential time on it";

    let (found, remedy) = match shape {
        BacktrackingShape::RepeatedQuantifier => (
            "repeats a group without an upper bound, and the group holds one item that is \
             itself repeated without one, as in `(a+)+`",
            "Repeat once: `(a+)+` matches the values `a+` does",
        ),
        BacktrackingShape::RepeatedAlternation => (
            "repeats a group without an upper bound, and the group's alternatives are \
             separated by `|`, as in `(cat|dog)+`",
            "Drop the repeat, or repeat a group of more than one item. Where every \
             alternative is one character, one class matches the same values: \
             `(?:[a-z]|[a-z0-9])*` matches the values `[a-z0-9]*` does. The shape is \
             refused whether or not the alternatives can match the same text, so \
             `(png|jpg)+` is refused too",
        ),
    };

    format!(
        "{found}. A browser backtracks on this shape, and this backend does not: on some \
         values, whether they match or not, a browser may take exponential time, and the \
         page stops responding while it does. {remedy}. {SHAPE_LIMIT}"
    )
}

/// The code and the sentence a divergent construct earns.
///
/// **One message per construct, because the reasons are not the same one.**
/// [#413](https://github.com/sujanto-gaws/kelir/issues/413) found a single
/// sentence — *ECMA-262's classes are ASCII and this crate's are Unicode* —
/// serving all of `\d`, `\w` and `\s`, and ending *write `[0-9]` rather than
/// `\d`* whatever the author had written. **For `\s` both halves were wrong**:
/// the two `\s` sets are Unicode on both sides and differ at exactly U+0085 and
/// U+FEFF, in opposite directions, and `[0-9]` is not a remedy for a whitespace
/// class. An author who believed it would have narrowed the browser as well as
/// the server.
///
/// **And one per case, because a negated class is not its positive class**
/// ([#466](https://github.com/sujanto-gaws/kelir/issues/466), record 16
/// findings 3 and 7). #451 matched `'d' | 'D'` and `'w' | 'W'`, so `^\D+$` was
/// told that `١٢٣` fails in the browser and passes here — the reverse of what
/// happens — and to write `[0-9]`, the complement of the class it had written.
/// Every sentence below was probed on both engines on 2026-09-17 (node
/// v24.15.0 against `regex` 1.13.1).
///
/// **A negated remedy claims no agreement between the engines**
/// ([#531](https://github.com/sujanto-gaws/kelir/issues/531), record 18
/// finding 4). It used to say it *settles the class and not* an emoji. Under
/// `i` the `\W` remedy splits at `ſ` and `K`, and under `u` the emoji premise
/// is false: the sentence read no flags. D-88's stopping rule strikes a claim
/// that has split rather than narrowing it, so the sentence now promises
/// nothing a probe can refute. It says the remedy is not a claim of
/// agreement, and it points at the registry's measurement.
///
/// **Nor does the `\w` remedy**
/// ([#553](https://github.com/sujanto-gaws/kelir/issues/553), record 19
/// finding 3). The `\w` and `\W` reasons both called their remedy *what the
/// browser was already doing*, and #538 left that clause beside the `\W`
/// disclaimer, so the reason said both. Under `i` the `\w` remedy splits at the
/// same `ſ` and `K`. D-88's rule struck the clause from both, and the `\w`
/// reason now carries the same limit as the negated ones.
///
/// **`\p{…}` is refused, and its reason is the one without `u`.** Without `u`
/// the browser reads a literal letter. #466 gave a rule carrying `u` a reason of
/// its own — the browser reads a property then too, but the two accept
/// different spellings — and **#944 removed that arm**: `u` is no longer flags
/// that store, a rule carrying it is [`check_regex_flags`]'s refusal, and
/// [`check_patterns`] does not judge its pattern, so nothing reached the arm.
/// So this reads no flags at all.
///
/// [#944]: https://github.com/sujanto-gaws/kelir/issues/944
fn divergence_reason(construct: &DivergentConstruct) -> (&'static str, String) {
    /// What a written-out remedy does not promise, said once.
    const REMEDY_LIMIT: &str = "This remedy is not a claim that the browser and this \
         server agree about every character it admits; the Validation Rule Registry's `regex` \
         warning has what was measured to split";

    match construct {
        DivergentConstruct::Class('d') => (
            PATTERN_CLASS_NOT_PINNED,
            "ECMA-262 reads `\\d` as ASCII `0-9`; this crate reads it as Unicode `Nd`, so `١٢٣` \
             fails in the browser and passes here. Write the class out: `[0-9]`"
                .to_owned(),
        ),
        DivergentConstruct::Class('D') => (
            PATTERN_CLASS_NOT_PINNED,
            format!(
                "ECMA-262 reads `\\D` as anything but ASCII `0-9`; this crate reads it as anything \
                 but Unicode `Nd`, so `١٢٣` passes `^\\D+$` in the browser and fails here. Write \
                 the class out: `[^0-9]`. {REMEDY_LIMIT}"
            ),
        ),
        DivergentConstruct::Class('w') => (
            PATTERN_CLASS_NOT_PINNED,
            format!(
                "ECMA-262 reads `\\w` as `[A-Za-z0-9_]`; this crate reads it as Unicode word \
                 characters, so `café` fails in the browser and passes here. Write the class out: \
                 `[A-Za-z0-9_]`. {REMEDY_LIMIT}"
            ),
        ),
        DivergentConstruct::Class('W') => (
            PATTERN_CLASS_NOT_PINNED,
            format!(
                "ECMA-262 reads `\\W` as anything but `[A-Za-z0-9_]`; this crate reads it as \
                 anything but a Unicode word character, so `é` passes `^\\W$` in the browser and \
                 fails here. Write the class out: `[^A-Za-z0-9_]`. {REMEDY_LIMIT}"
            ),
        ),
        DivergentConstruct::Class('S') => (
            PATTERN_CLASS_NOT_PINNED,
            format!(
                "`\\S` is anything but Unicode whitespace on both sides, and the two whitespace \
                 sets differ at exactly two characters — so U+0085 NEXT LINE passes `^\\S$` only \
                 in the browser, and U+FEFF BYTE ORDER MARK passes it only here. Write out the \
                 characters this field should not treat as space, such as `[^ \\t\\r\\n]` — and \
                 note that is wider than either side's `\\S` rather than equal to it: it admits a \
                 no-break space, which neither does. {REMEDY_LIMIT}"
            ),
        ),
        DivergentConstruct::Class(class) => (
            PATTERN_CLASS_NOT_PINNED,
            format!(
                "`\\{class}` is Unicode whitespace on both sides and the two sets differ at \
                 exactly two characters — U+0085 NEXT LINE, which only this crate matches, and \
                 U+FEFF BYTE ORDER MARK, which only the browser does. Write out the characters \
                 this field should treat as space, such as `[ \\t\\r\\n]` — and note that is \
                 narrower than either side's `\\{class}` rather than equal to it"
            ),
        ),
        DivergentConstruct::WordBoundary('B') => (
            PATTERN_CONSTRUCT_NOT_PORTABLE,
            "ECMA-262 decides `\\B` over `[A-Za-z0-9_]` and this crate over Unicode word \
             characters, so `caf\\B` does not match `café` in the browser and does here. **There \
             is no spelling of `\\B` both sides agree on** — express it with the characters the \
             field allows next to it, such as `caf[A-Za-z0-9_]` where that character may be part \
             of the match"
                .to_owned(),
        ),
        DivergentConstruct::WordBoundary(boundary) => (
            PATTERN_CONSTRUCT_NOT_PORTABLE,
            format!(
                "ECMA-262 defines `\\{boundary}` over `[A-Za-z0-9_]` and this crate defines it \
                 over Unicode word characters, so `caf\\b` matches `café` in the browser and not \
                 here. **There is no spelling of `\\{boundary}` both sides agree on** — express \
                 the boundary with the characters the field allows, such as `(^|[^A-Za-z0-9_])`"
            ),
        ),
        DivergentConstruct::PosixClass(name) => (
            PATTERN_CLASS_NOT_PINNED,
            format!(
                "ECMA-262 has no POSIX bracket expressions: where this crate reads `[[:{name}:]]` \
                 as a named class, the browser reads an ordinary class containing `[`, `:` and the \
                 letters of the name — a different set rather than a wider or narrower one. Write \
                 the class out, such as `[0-9]` rather than `[[:digit:]]`"
            ),
        ),
        DivergentConstruct::UnicodeProperty(property) => (
            PATTERN_CLASS_NOT_PINNED,
            format!(
                "ECMA-262 reads `\\{property}{{…}}` only under the `u` flag, which this rule does \
                 not carry; without it the browser reads a literal `{property}` followed by the \
                 braces. Write the class out with the characters the field allows, such as \
                 `[0-9]` if ASCII digits are what it wants"
            ),
        ),
    }
}

/// The operators one component's expressions use, against the Calculation Rule
/// Registry and the `conditional` floor.
///
/// **This is the walk [`super::jfss`] used to carry**, moved here rather than
/// added beside it. It was a second traversal of the component tree with its
/// own idea of §4.3.1's three container shapes, which is the duplication
/// `container_children_at`'s own doc comment warns about — and the catalogue
/// already has to visit every data component to build the graph. One walk, both
/// registries, which is what makes AC1's *resolves against both* a single gate
/// rather than two that could disagree about which components exist.
///
/// **For a `data` component.** The catalogue holds no other role, so every
/// other one is [`check_role_operators`]'s, with the same check (#948).
fn check_operator_sets(entry: &Entry<'_>, details: &mut Vec<ValidationDetail>) {
    check_expression_operators(entry.component, &entry.path, details);
}

/// One component's `calculate` against the Calculation Rule Registry and its
/// `conditional.logic` against the floor, whatever its role.
fn check_expression_operators(component: &Value, here: &str, details: &mut Vec<ValidationDetail>) {
    if let Some(calculate) = component.get("calculate") {
        check_operators(
            calculate,
            CALCULATE_OPERATORS,
            &format!("{here}.calculate"),
            details,
        );
    }

    if let Some(logic) = component
        .get("conditional")
        .and_then(|conditional| conditional.get("logic"))
    {
        check_operators(
            logic,
            CONDITIONAL_OPERATORS,
            &format!("{here}.conditional.logic"),
            details,
        );
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn field(key: &str, calculate: Value) -> Value {
        json!({
            "id": key, "role": "data", "type": "number", "key": key, "label": key,
            "validation": {"type": "number"},
            "calculate": calculate,
        })
    }

    fn plain(key: &str) -> Value {
        json!({
            "id": key, "role": "data", "type": "number", "key": key, "label": key,
            "validation": {"type": "number"},
        })
    }

    fn definition(components: Vec<Value>) -> Value {
        json!({"formId": "f", "version": "2.0.1", "components": components})
    }

    fn keys(order: &[&Value]) -> Vec<String> {
        order
            .iter()
            .filter_map(|component| data_key(component).map(str::to_owned))
            .collect()
    }

    fn ordered(components: &[Value]) -> Vec<String> {
        let refs: Vec<&Value> = components.iter().collect();

        keys(&evaluation_order(&refs).expect("acyclic"))
    }

    fn codes(details: &[ValidationDetail]) -> Vec<&str> {
        details.iter().map(|detail| detail.code.as_str()).collect()
    }

    // -- The order ---------------------------------------------------------

    /// **AC2, at the unit.** The definition declares `c`, then `b`, then `a`;
    /// the data says `a` feeds `b` feeds `c`.
    ///
    /// **Seen red, 2026-09-08.** [`ScopeCatalogue::order`] returning the
    /// entries in declaration order — exactly the behaviour this module was
    /// written to replace — reddens this and eleven others in the module: the
    /// graph is what almost every test here is about, so a mutation to it is
    /// broad rather than sharp, and that is worth knowing before reading a
    /// failure list.
    #[test]
    fn orders_a_chain_declared_backwards_by_its_dependencies() {
        let components = vec![
            field("c", json!({"+": [{"var": "b"}, 1]})),
            field("b", json!({"+": [{"var": "a"}, 1]})),
            plain("a"),
        ];

        assert_eq!(ordered(&components), ["a", "b", "c"]);
    }

    #[test]
    fn leaves_an_independent_scope_in_declaration_order() {
        // Nothing depends on anything, so the answer is the author's own order
        // rather than a permutation of it.
        let components = vec![plain("a"), plain("b"), plain("c")];

        assert_eq!(ordered(&components), ["a", "b", "c"]);
    }

    #[test]
    fn orders_a_repeater_before_the_total_that_reads_it() {
        // The registry §6.1 shape, declared backwards: the grand total is
        // first and the rows it sums are second.
        let components = vec![
            field(
                "grand_total",
                json!({"sum": [{"map": [
                    {"var": "line_items"},
                    {"*": [{"var": "unit_price"}, {"var": "quantity"}]}
                ]}]}),
            ),
            json!({
                "id": "lines", "role": "data", "type": "datagrid", "key": "line_items",
                "label": "Lines", "validation": {"type": "array"},
                "components": [plain("quantity"), plain("unit_price")]
            }),
        ];

        assert_eq!(ordered(&components), ["line_items", "grand_total"]);
    }

    /// The iterator scope, which is the edge a naive `var` search invents.
    ///
    /// `unit_price` is read inside the `map`'s body, against a *row*. A
    /// top-level field of the same name is a different field, and an edge to it
    /// would be a dependency the definition does not have — here it would close
    /// a loop and refuse a definition that is fine.
    #[test]
    fn does_not_read_an_iterator_body_as_a_dependency_of_the_outer_scope() {
        let components = vec![
            field("unit_price", json!({"+": [{"var": "grand_total"}, 1]})),
            field(
                "grand_total",
                json!({"sum": [{"map": [
                    {"var": "line_items"},
                    {"*": [{"var": "unit_price"}, {"var": "quantity"}]}
                ]}]}),
            ),
            json!({
                "id": "lines", "role": "data", "type": "datagrid", "key": "line_items",
                "label": "Lines", "validation": {"type": "array"},
                "components": [plain("quantity")]
            }),
        ];

        assert_eq!(
            ordered(&components),
            ["line_items", "grand_total", "unit_price"]
        );
    }

    #[test]
    fn reads_a_field_through_a_layout_container_as_a_sibling() {
        // A fieldset is transparent: `total` and `amount` write into one
        // record, so the edge between them is real and the order is by data.
        let components = vec![
            json!({
                "id": "panel", "role": "layout", "type": "fieldset",
                "components": [field("total", json!({"*": [{"var": "amount"}, 2]}))]
            }),
            plain("amount"),
        ];

        assert_eq!(ordered(&components), ["amount", "total"]);
    }

    #[test]
    fn reads_a_field_through_a_named_slot_container_too() {
        // §4.3.1's other two shapes. A traversal that knows only `components`
        // silently drops everything inside a column.
        let components = vec![
            json!({
                "id": "cols", "role": "layout", "type": "columns",
                "columns": [{"width": 6, "components": [
                    field("total", json!({"*": [{"var": "amount"}, 2]}))
                ]}]
            }),
            plain("amount"),
        ];

        assert_eq!(ordered(&components), ["amount", "total"]);
    }

    #[test]
    fn a_var_naming_nothing_in_the_scope_is_not_an_edge() {
        let components = vec![field("total", json!({"*": [{"var": "nowhere"}, 2]}))];

        assert_eq!(ordered(&components), ["total"]);
    }

    #[test]
    fn reads_a_dotted_path_as_a_dependency_on_its_head() {
        let components = vec![
            field("city", json!({"var": "address.city"})),
            plain("address"),
        ];

        assert_eq!(ordered(&components), ["address", "city"]);
    }

    #[test]
    fn reads_a_var_with_a_default_beside_it() {
        let components = vec![
            field("total", json!({"+": [{"var": ["amount", 0]}, 1]})),
            plain("amount"),
        ];

        assert_eq!(ordered(&components), ["amount", "total"]);
    }

    // -- The cycles --------------------------------------------------------

    fn cycle_of(components: &[Value]) -> Cycle {
        let refs: Vec<&Value> = components.iter().collect();

        evaluation_order(&refs).expect_err("cyclic")
    }

    /// **AC3, at the unit**: both fields are named.
    #[test]
    fn refuses_two_fields_that_calculate_from_each_other() {
        let cycle = cycle_of(&[
            field("a", json!({"+": [{"var": "b"}, 1]})),
            field("b", json!({"+": [{"var": "a"}, 1]})),
        ]);

        assert_eq!(cycle.keys.len(), 2);
        assert!(cycle.keys.contains(&"a".to_owned()));
        assert!(cycle.keys.contains(&"b".to_owned()));
    }

    #[test]
    fn refuses_a_field_that_calculates_from_itself() {
        let cycle = cycle_of(&[field("a", json!({"+": [{"var": "a"}, 1]}))]);

        assert_eq!(cycle.keys, ["a"]);
        assert_eq!(cycle.describe(), "`a` → `a`");
    }

    #[test]
    fn refuses_a_longer_loop_and_names_every_field_on_it() {
        let cycle = cycle_of(&[
            field("a", json!({"var": "b"})),
            field("b", json!({"var": "c"})),
            field("c", json!({"var": "a"})),
        ]);

        assert_eq!(cycle.keys.len(), 3);
        assert_eq!(cycle.describe(), "`a` → `b` → `c` → `a`");
    }

    /// S12.2 says *both* properties, and this is the shape that makes it worth
    /// saying: neither expression is a loop on its own.
    #[test]
    fn refuses_a_loop_that_runs_through_a_conditional() {
        let mut reason = plain("approval_reason");
        reason["conditional"] =
            json!({"action": "show", "logic": {">": [{"var": "grand_total"}, 1000]}});

        let cycle = cycle_of(&[
            field("grand_total", json!({"+": [{"var": "approval_reason"}, 0]})),
            reason,
        ]);

        assert_eq!(cycle.keys.len(), 2);
    }

    /// The mirror of the test above, and the reason a `conditional` self-edge
    /// is dropped: S10.2 decides visibility against the complete payload, so a
    /// component whose own value decides whether it is stored is ordinary.
    #[test]
    fn a_conditional_reading_its_own_field_is_not_a_cycle() {
        let mut notes = plain("notes");
        notes["conditional"] = json!({"action": "show", "logic": {"!!": {"var": "notes"}}});

        assert_eq!(ordered(&[notes]), ["notes"]);
    }

    #[test]
    fn a_calculate_reading_the_whole_record_is_a_cycle() {
        // `{"var": ""}` is every key in the scope, which includes the field
        // being computed — so the field is computed from a record containing
        // itself.
        let cycle = cycle_of(&[field("snapshot", json!({"var": ""})), plain("a")]);

        assert!(cycle.keys.contains(&"snapshot".to_owned()));
    }

    #[test]
    fn a_conditional_reading_the_whole_record_is_not_a_cycle() {
        // It reads every *other* key, which is an ordering constraint and not a
        // loop — so `a` runs first and the definition publishes.
        let mut notes = plain("notes");
        notes["conditional"] = json!({"action": "show", "logic": {"!!": {"var": ""}}});

        assert_eq!(ordered(&[notes, plain("a")]), ["a", "notes"]);
    }

    #[test]
    fn reads_missing_as_a_reference_to_the_keys_it_names() {
        let mut total = field("total", json!({"+": [{"var": "amount"}, 1]}));
        total["conditional"] = json!({"action": "hide", "logic": {"missing": ["amount"]}});

        assert_eq!(ordered(&[total, plain("amount")]), ["amount", "total"]);
    }

    fn paths(expression: &Value) -> Vec<&str> {
        let mut found = Vec::new();
        visit_paths(expression, &mut |path| found.push(path));
        found
    }

    /// The walk both readers share (#706): whole paths, in the order they are
    /// read, from `var`, `missing` and `missing_some`.
    #[test]
    fn visits_each_path_whole_and_in_the_order_it_is_read() {
        let expression = json!({"and": [
            {"var": "address.city"},
            {"var": ["total", 0]},
            {"missing": ["a.b", 3, "c"]},
            {"missing_some": [1, ["d", "e.f"]]},
            {"missing": "g"},
            {"var": ""},
            {"var": 2},
            {"var": [{"var": "dynamic"}]}
        ]});

        assert_eq!(
            paths(&expression),
            ["address.city", "total", "a.b", "c", "d", "e.f", "g", ""]
        );
    }

    /// Each iterator's first operand is read in this scope and its body is not,
    /// and `reduce`'s initial value is read here too, after the source (#789):
    /// the engine evaluates it once, in this scope.
    #[test]
    fn visits_an_iterators_source_and_a_reduces_initial_value_and_no_body() {
        for operator in ["map", "filter", "all", "some", "none"] {
            let expression = json!({operator: [{"var": "lines"}, {">": [{"var": "qty"}, 1]}]});

            assert_eq!(paths(&expression), ["lines"], "{operator}");
        }

        let reduce = json!({"reduce": [
            {"var": "lines"},
            {"+": [{"var": "current.qty"}, {"var": "accumulator"}]},
            {"var": "start"}
        ]});
        assert_eq!(paths(&reduce), ["lines", "start"]);

        let nested = json!({"reduce": [
            {"var": "lines"},
            {"var": "current"},
            {"reduce": [{"var": "others"}, {"var": "current"}, {"var": "start"}]}
        ]});
        assert_eq!(paths(&nested), ["lines", "others", "start"]);

        let two = json!({"reduce": [{"var": "lines"}, {"var": "current"}]});
        assert_eq!(paths(&two), ["lines"]);

        // Only `reduce` has one: a third operand elsewhere is an evaluation
        // error, not a read.
        let third = json!({"some": [{"var": "lines"}, {"var": "qty"}, {"var": "start"}]});
        assert_eq!(paths(&third), ["lines"]);

        // The shorthand, with the argument given directly.
        assert_eq!(paths(&json!({"some": {"var": "lines"}})), ["lines"]);
    }

    /// A default that is an expression reads what it says, after the path.
    #[test]
    fn visits_a_vars_default() {
        assert_eq!(
            paths(&json!({"var": ["total", {"var": "fallback"}]})),
            ["total", "fallback"]
        );
        assert_eq!(
            paths(&json!({"var": [0, {"var": "fallback"}]})),
            ["fallback"]
        );
        assert_eq!(paths(&json!({"var": ["total", 0]})), ["total"]);
        assert_eq!(paths(&json!({"var": [1, "total"]})), Vec::<&str>::new());
    }

    /// What `missing` and `missing_some` are handed is read, not only literal
    /// names: an expression among them, a list inside a list, the count.
    #[test]
    fn visits_what_the_operands_of_missing_read() {
        assert_eq!(paths(&json!({"missing": {"var": "names"}})), ["names"]);
        assert_eq!(
            paths(&json!({"missing": ["a", {"var": "names"}, ["b", {"var": "more"}]]})),
            ["a", "names", "b", "more"]
        );
        assert_eq!(
            paths(&json!({"missing_some": [{"var": "count"}, ["a", {"var": "names"}]]})),
            ["count", "a", "names"]
        );
        assert_eq!(
            paths(&json!({"missing_some": [1, {"var": "names"}]})),
            ["names"]
        );
    }

    /// **A computed `var` stays unseen by the walk** (#789): a form is refused
    /// for one at publish, by the scan, and reading it as the whole scope here
    /// would invent edges.
    #[test]
    fn visits_nothing_of_a_computed_var() {
        for operand in [
            json!({"if": [true, "a", "b"]}),
            json!({"var": "which"}),
            json!([{"var": "which"}, {"var": "default"}]),
            json!([[1], "a"]),
        ] {
            let expression = json!({"var": operand});

            assert_eq!(paths(&expression), Vec::<&str>::new(), "{operand}");
            assert!(reads_computed_path(&expression), "{operand}");
        }
    }

    /// The scan enters what the walk does not: a body.
    #[test]
    fn the_scan_for_a_computed_path_enters_a_body_and_finds_a_computed_name() {
        for expression in [
            json!({"some": [{"var": "lines"}, {"var": [[1], "a"]}]}),
            json!({"reduce": [{"var": "lines"}, {"var": {"var": "a"}}, 0]}),
            json!({"missing": {"var": "names"}}),
            json!({"missing": ["a", [{"var": "name"}]]}),
            json!({"missing_some": [1, {"var": "names"}]}),
            json!({"missing_some": [{"var": {"var": "a"}}, ["a"]]}),
            json!({"var": ["a", {"var": {"var": "b"}}]}),
        ] {
            assert!(reads_computed_path(&expression), "{expression}");
        }

        for expression in [
            json!({"var": 0}),
            json!({"var": null}),
            json!({"var": []}),
            json!({"var": ""}),
            json!({"var": [1, "a"]}),
            json!({"var": ["a", 0]}),
            json!({"var": ["a", {"var": "b"}]}),
            json!({"missing": ["a", 3, ["b"]]}),
            json!({"missing_some": [{"var": "count"}, ["a"]]}),
            json!({"some": [{"var": "lines"}, {"var": "qty"}]}),
        ] {
            assert!(!reads_computed_path(&expression), "{expression}");
        }
    }

    /// **#789 AC15.** `total` reads `b` only through `reduce`'s initial value,
    /// and `b` is declared after it, so the edge is what puts `b` first.
    #[test]
    fn an_initial_value_is_a_dependency_and_a_literal_one_is_not() {
        let total = |initial: Value| {
            field(
                "total",
                json!({"reduce": [
                    {"var": "lines"},
                    {"+": [{"var": "current"}, {"var": "accumulator"}]},
                    initial
                ]}),
            )
        };

        assert_eq!(
            ordered(&[total(json!({"var": "b"})), plain("b")]),
            ["b", "total"]
        );
        assert_eq!(ordered(&[total(json!(0)), plain("b")]), ["total", "b"]);
    }

    /// **#789 AC15.** A loop through an initial value is a loop.
    #[test]
    fn a_loop_through_an_initial_value_is_a_cycle() {
        let details = definition_errors(&definition(vec![
            field(
                "a",
                json!({"reduce": [{"var": "lines"}, {"var": "current"}, {"var": "b"}]}),
            ),
            field("b", json!({"+": [{"var": "a"}, 1]})),
        ]));

        assert_eq!(codes(&details), [CALCULATION_CYCLE]);
    }

    /// **#789.** What a workflow refuses at a source, the whole scope or a
    /// list holding it, binds workflows only: a form is what it was.
    #[test]
    fn a_form_iterating_its_whole_record_is_not_refused() {
        for source in [
            json!({"var": ""}),
            json!({"var": null}),
            json!([{"var": ""}]),
        ] {
            let mut notes = plain("notes");
            notes["conditional"] = json!({
                "action": "show",
                "logic": {"some": [source, {">": [{"var": "qty"}, 1]}]}
            });

            assert!(definition_errors(&definition(vec![notes])).is_empty());
        }
    }

    /// **#789.** The other half of what a form kept. A `calculate` holding the
    /// whole record reads the field it fills, so `{"var": ""}` as a source is the
    /// self-loop it was before the walk learned anything: `t` → `t`, and not a
    /// refusal of the iterator. `{"var": null}` names no path to the walk, so it
    /// is no edge and no save refuses it; its publish does (#936, D-137 B).
    #[test]
    fn a_calculate_iterating_its_whole_record_is_the_self_loop_it_was() {
        let summing = |source: Value| {
            field(
                "t",
                json!({"reduce": [
                    source,
                    {"+": [{"var": "current"}, {"var": "accumulator"}]},
                    0
                ]}),
            )
        };

        for source in [json!({"var": ""}), json!([{"var": ""}])] {
            let details = definition_errors(&definition(vec![plain("qty"), summing(source)]));

            assert_eq!(codes(&details), [CALCULATION_CYCLE]);
            assert!(
                details[0].message.contains("`t` → `t`"),
                "{}",
                details[0].message
            );
        }

        let whole = definition(vec![plain("qty"), summing(json!({"var": null}))]);

        assert!(definition_errors(&whole).is_empty());
        assert_eq!(
            refused_whole_at(&whole),
            ["definition.components.1.calculate"]
        );
    }

    /// **#822 AC8**, #789 AC16 turned round. A computed `var` that names a field
    /// in a loop is still no loop this engine can see: the walk and the save are
    /// what they were, and the publish's own check refuses each expression.
    #[test]
    fn a_form_with_a_computed_var_is_refused_at_publish_and_gets_no_edge() {
        let a = field("a", json!({"+": [{"var": {"var": "which"}}, 1]}));
        let b = field("b", json!({"+": [{"var": [[1], "a"]}, 1]}));

        assert_eq!(ordered(&[a.clone(), b.clone()]), ["a", "b"]);

        let document = definition(vec![a, b]);

        assert!(definition_errors(&document).is_empty());
        assert_eq!(
            refused_at(&document),
            [
                "definition.components.0.calculate",
                "definition.components.1.calculate"
            ]
        );
    }

    /// The paths a publish refuses, each detail held to the one shape it has.
    fn refused_at(document: &Value) -> Vec<String> {
        computed_path_errors(document)
            .into_iter()
            .map(|detail| {
                assert_eq!(detail.rule, "expressionPath");
                assert_eq!(detail.code, EXPRESSION_PATH_COMPUTED);
                assert_eq!(detail.message, COMPUTED_PATH_MESSAGE);
                detail.path
            })
            .collect()
    }

    /// **#822 AC2 and AC3.** Every position the scan reads, in either property,
    /// and two shapes in one expression are one detail.
    #[test]
    fn a_publish_refuses_each_computed_shape_once_in_either_property() {
        let computed = json!({"var": {"var": "which"}});
        let bodies = ["map", "filter", "all", "some", "none"]
            .map(|iterator| json!({iterator: [{"var": "rows"}, computed]}));
        let others = [
            computed.clone(),
            json!({"var": [[1], "a"]}),
            json!({"var": [{"var": "which"}, 0]}),
            json!({"reduce": [{"var": "rows"}, computed, 0]}),
            json!({"reduce": [{"var": "rows"}, {"var": "current"}, computed]}),
            json!({"var": ["a", computed]}),
            json!({"missing": {"var": "names"}}),
            json!({"missing": ["a", [{"var": "name"}]]}),
            json!({"missing_some": [1, {"var": "names"}]}),
            json!({"missing_some": [computed, ["a"]]}),
            json!({"+": [computed, {"var": [[1], "a"]}]}),
        ];

        for expression in bodies.into_iter().chain(others) {
            let mut shown = plain("t");
            shown["conditional"] = json!({"action": "show", "logic": expression});

            assert_eq!(
                refused_at(&definition(vec![field("t", expression.clone())])),
                ["definition.components.0.calculate"],
                "{expression}"
            );
            assert_eq!(
                refused_at(&definition(vec![shown])),
                ["definition.components.0.conditional.logic"],
                "{expression}"
            );
        }
    }

    /// **#822 AC4.** Each of §4.3.1's three shapes and a row template, nested
    /// either way round, at the path of the field itself.
    #[test]
    fn a_publish_reaches_a_container_and_a_row_each_at_its_own_path() {
        let computed = || field("t", json!({"var": {"var": "which"}}));
        let inside = |kind: &str, children: Vec<Value>| match kind {
            "datagrid" => json!({
                "id": "g", "role": "data", "type": "datagrid", "key": "g", "label": "G",
                "validation": {"type": "array"}, "components": children
            }),
            "fieldset" => json!({
                "id": "f", "role": "layout", "type": "fieldset", "components": children
            }),
            slot => json!({
                "id": "s", "role": "layout", "type": slot,
                slot: [{"components": []}, {"components": children}]
            }),
        };

        for (component, path) in [
            (
                inside("fieldset", vec![plain("p"), computed()]),
                "components.1",
            ),
            (
                inside("columns", vec![computed()]),
                "columns.1.components.0",
            ),
            (inside("tabs", vec![computed()]), "tabs.1.components.0"),
            (
                inside("datagrid", vec![plain("p"), computed()]),
                "components.1",
            ),
            (
                inside("fieldset", vec![inside("datagrid", vec![computed()])]),
                "components.0.components.0",
            ),
            (
                inside("datagrid", vec![inside("tabs", vec![computed()])]),
                "components.0.tabs.1.components.0",
            ),
        ] {
            assert_eq!(
                refused_at(&definition(vec![component])),
                [format!("definition.components.0.{path}.calculate")]
            );
        }
    }

    /// **#822 AC6.** The document's order: a row where its grid is declared,
    /// which is not the order [`check_scope`] reports in, and `calculate` before
    /// `conditional.logic`.
    #[test]
    fn a_publish_reports_in_declaration_order_calculate_first() {
        let computed = json!({"var": {"var": "which"}});
        let mut after = field("after", computed.clone());
        after["conditional"] = json!({"action": "show", "logic": computed});

        assert_eq!(
            refused_at(&definition(vec![
                json!({
                    "id": "g", "role": "data", "type": "datagrid", "key": "g", "label": "G",
                    "validation": {"type": "array"},
                    "components": [field("t", computed.clone())]
                }),
                after,
            ])),
            [
                "definition.components.0.components.0.calculate",
                "definition.components.1.calculate",
                "definition.components.1.conditional.logic",
            ]
        );
    }

    /// **#822 AC4, on every role.** A component the catalogue does not hold is
    /// read all the same, each at its own path, a container before its children.
    #[test]
    fn a_publish_reads_a_layout_and_a_display_at_their_own_paths() {
        let computed = json!({"var": {"var": "which"}});
        let hidden = |mut component: Value| {
            component["conditional"] = json!({"action": "show", "logic": computed});
            component
        };
        let panel = |children: Vec<Value>| json!({"id": "f", "role": "layout", "type": "fieldset", "components": children});
        let note = json!({"id": "n", "role": "display", "type": "paragraph"});
        let mut echo = note.clone();
        echo["calculate"] = computed.clone();

        for (component, paths) in [
            (hidden(panel(vec![plain("p")])), vec!["conditional.logic"]),
            (hidden(note.clone()), vec!["conditional.logic"]),
            (echo, vec!["calculate"]),
            (
                panel(vec![hidden(panel(vec![plain("p")]))]),
                vec!["components.0.conditional.logic"],
            ),
            (
                panel(vec![hidden(note)]),
                vec!["components.0.conditional.logic"],
            ),
            (
                hidden(panel(vec![field("t", computed.clone())])),
                vec!["conditional.logic", "components.0.calculate"],
            ),
        ] {
            let expected: Vec<String> = paths
                .iter()
                .map(|path| format!("definition.components.0.{path}"))
                .collect();

            assert_eq!(refused_at(&definition(vec![component])), expected);
        }
    }

    /// **#822 AC10.** It says what to write and names no path: the one read is
    /// the thing nobody knows.
    #[test]
    fn the_refusal_says_what_to_write_and_names_no_path() {
        let document = definition(vec![field("secret", json!({"var": {"var": "hidden"}}))]);
        let details = computed_path_errors(&document);
        let message = &details[0].message;

        for wanted in [
            "Write each path as a string, with any default beside it",
            "an iterator's body reads only its element",
            "JFSS",
        ] {
            assert!(message.contains(wanted), "{message}");
        }

        for unwanted in ["secret", "hidden", "JWSS", "context"] {
            assert!(!message.contains(unwanted), "{message}");
        }
    }

    /// **#947 criteria 1 and 2.** The message, exactly, on every role and in a
    /// row template. It claims no loop: a display and a layout are no node of
    /// the graph, so none can run through them (the ruling #941 made for the
    /// whole-record message).
    #[test]
    fn a_computed_path_refusal_says_what_it_reads_and_claims_no_loop() {
        let computed = json!({"var": {"var": "which"}});
        let shown = |mut component: Value| {
            component["conditional"] = json!({"action": "show", "logic": computed});
            component
        };
        let mut echo = json!({"id": "n", "role": "display", "type": "paragraph"});
        echo["calculate"] = computed.clone();
        let panel = json!({
            "id": "f", "role": "layout", "type": "fieldset", "components": [plain("p")]
        });
        let grid = json!({
            "id": "g", "role": "data", "type": "datagrid", "key": "g", "label": "G",
            "validation": {"type": "array"}, "components": [field("t", computed.clone())]
        });

        for (component, path) in [
            (field("t", computed.clone()), "calculate"),
            (echo, "calculate"),
            (shown(panel), "conditional.logic"),
            (shown(plain("t")), "conditional.logic"),
            (grid, "components.0.calculate"),
        ] {
            let details = computed_path_errors(&definition(vec![component]));

            assert_eq!(details.len(), 1, "{path}: {details:?}");
            assert_eq!(details[0].path, format!("definition.components.0.{path}"));
            assert_eq!(
                details[0].message,
                "A `var`, `missing` or `missing_some` in this expression works out the path it \
                 reads as it runs, or climbs out of its scope to read it, so a publish cannot see \
                 what it reads. Write each path as a string, with any default beside it; an \
                 iterator's body reads only its element (JFSS S12.2).",
                "{path}"
            );
            assert!(!details[0].message.contains("loop"), "{path}");
        }
    }

    // -- A `calculate` reading the whole record (#936, D-137 B) --------------

    /// The `var` operands that name no path, so read the whole record.
    /// `[null, X]` is not one: the probe below answers `null` for it.
    fn whole_record_operands() -> [Value; 3] {
        [json!(null), json!([]), json!([null])]
    }

    /// The paths a publish refuses for a whole-record read, each detail held
    /// to the shape it has.
    fn refused_whole_at(document: &Value) -> Vec<String> {
        computed_path_errors(document)
            .into_iter()
            .map(|detail| {
                assert_eq!(detail.rule, "expressionPath");
                assert_eq!(detail.code, EXPRESSION_PATH_COMPUTED);
                assert_eq!(detail.message, WHOLE_RECORD_MESSAGE);
                detail.path
            })
            .collect()
    }

    /// **#936 AC-48-4, the probe**, with the engine the backend evaluates
    /// with. `null`, `[]` and `[null]` answer the whole record; `[null, "a"]`
    /// answers `null`, takes no default and reads nothing, so it stays
    /// accepted. Seen red first against a wrong expectation (the record's
    /// `a` for all four), which printed the four answers this asserts.
    #[test]
    fn each_operand_naming_no_path_evaluates_to_the_whole_record() {
        let evaluator = crate::modules::rad::evaluator::RuleEvaluator::new();
        let record = json!({"a": 1, "b": "two"});
        let read = |operand: &Value| {
            evaluator
                .evaluate(&json!({"var": operand}), &record)
                .expect("the read evaluates")
        };

        for operand in whole_record_operands() {
            assert_eq!(read(&operand), record, "{operand}");
        }

        assert_eq!(read(&json!([null, "a"])), Value::Null);
    }

    /// **#936 AC-48-1 and AC-48-2.** Every position the scope walk reads, in a
    /// `calculate`. An iterator's body, where the read is the element, is not
    /// refused, and neither is a path that names a field, `0`, `[1, "a"]` or
    /// `[null, "a"]`, which the probe answers `null` for.
    #[test]
    fn a_publish_refuses_a_calculate_reading_the_whole_record_where_the_walk_reads() {
        for operand in whole_record_operands() {
            let read = json!({"var": operand});
            let sources: Vec<Value> = ITERATORS
                .iter()
                .map(|&iterator| json!({iterator: [read, {"var": "qty"}, 0]}))
                .collect();
            let bodies: Vec<Value> = ITERATORS
                .iter()
                .map(|&iterator| json!({iterator: [{"var": "rows"}, read, 0]}))
                .collect();
            let others = [
                read.clone(),
                json!({"if": [read, 1, 0]}),
                json!({"merge": [[1], read]}),
                json!({"+": [1, {"*": [2, read]}]}),
                json!({"!!": [read]}),
                json!({"var": ["a", read]}),
                json!({"var": [0, read]}),
                json!({"reduce": [{"var": "rows"}, {"var": "current"}, read]}),
                json!({"map": [{"map": [read, {"var": "x"}]}, {"var": "y"}]}),
            ];

            for expression in sources.into_iter().chain(others) {
                assert_eq!(
                    refused_whole_at(&definition(vec![
                        plain("a"),
                        field("t", expression.clone())
                    ])),
                    ["definition.components.1.calculate"],
                    "{expression}"
                );
            }

            for expression in bodies {
                assert!(
                    computed_path_errors(&definition(vec![field("t", expression.clone())]))
                        .is_empty(),
                    "{expression}"
                );
            }
        }

        for operand in [
            json!(0),
            json!([1, "a"]),
            json!([null, "a"]),
            json!(["a", 0]),
            json!("a"),
        ] {
            let expression = json!({"var": operand});

            assert!(
                computed_path_errors(&definition(vec![plain("a"), field("t", expression)]))
                    .is_empty(),
                "{operand}"
            );
        }
    }

    /// **#936 AC-48-2.** A row template's `calculate`, and a `calculate` on a
    /// layout and a display, each at its own path.
    #[test]
    fn a_publish_refuses_a_whole_record_read_in_a_row_and_on_any_role() {
        let read = json!({"var": null});
        let grid = json!({
            "id": "g", "role": "data", "type": "datagrid", "key": "g", "label": "G",
            "validation": {"type": "array"}, "components": [field("t", read.clone())]
        });
        let mut panel = json!({"id": "f", "role": "layout", "type": "fieldset", "components": []});
        let mut note = json!({"id": "n", "role": "display", "type": "paragraph"});

        panel["calculate"] = read.clone();
        note["calculate"] = read;

        assert_eq!(
            refused_whole_at(&definition(vec![grid, panel, note])),
            [
                "definition.components.0.components.0.calculate",
                "definition.components.1.calculate",
                "definition.components.2.calculate",
            ]
        );
    }

    /// **#936 AC-48-3.** A computed shape and a whole-record read in one
    /// expression are one detail, with the computed message.
    #[test]
    fn a_computed_shape_beside_a_whole_record_read_is_one_computed_detail() {
        for operand in whole_record_operands() {
            let expression = json!({"+": [{"var": operand}, {"var": {"var": "which"}}]});

            assert_eq!(
                refused_at(&definition(vec![field("t", expression)])),
                ["definition.components.0.calculate"]
            );
        }
    }

    /// **#936 AC-48-5.** The message, exactly. It names no path, and since
    /// #941 (AC-49-8) it claims no loop, which a display cannot hold.
    #[test]
    fn a_whole_record_refusal_says_what_it_reads_and_names_no_path() {
        let details = computed_path_errors(&definition(vec![field(
            "secret",
            json!({"var": ["hidden", {"var": null}]}),
        )]));

        assert_eq!(details.len(), 1, "{details:?}");
        assert_eq!(
            details[0].message,
            "A `var` in this `calculate` names no field, so it reads the whole record, and a \
             publish cannot see which fields it depends on. Name each field it needs as a path of \
             its own (JFSS S12.2)."
        );
        assert!(
            !details[0].message.contains("loop"),
            "{}",
            details[0].message
        );
    }

    /// **#936 AC-48-6.** The same reads in a `conditional` are no cycle, on a
    /// data field and on a layout alike.
    #[test]
    fn a_conditional_reading_the_whole_record_is_not_refused_at_publish() {
        for operand in whole_record_operands() {
            let logic = json!({"!!": [{"var": operand}]});
            let mut shown = plain("t");
            shown["conditional"] = json!({"action": "show", "logic": logic});
            let panel = json!({
                "id": "f", "role": "layout", "type": "fieldset",
                "conditional": {"action": "show", "logic": logic}, "components": [plain("p")]
            });

            assert!(
                computed_path_errors(&definition(vec![shown, panel])).is_empty(),
                "{operand}"
            );
        }
    }

    /// **#936 AC-48-7.** Both refusals in one definition come in document
    /// order, a row where its grid is declared.
    #[test]
    fn whole_record_and_computed_refusals_come_in_document_order() {
        let whole = json!({"var": []});
        let computed = json!({"var": {"var": "which"}});
        let details = computed_path_errors(&definition(vec![
            field("a", whole.clone()),
            field("b", computed),
            json!({
                "id": "g", "role": "data", "type": "datagrid", "key": "g", "label": "G",
                "validation": {"type": "array"}, "components": [field("t", whole.clone())]
            }),
            field("d", whole),
        ]));
        let told: Vec<(&str, bool)> = details
            .iter()
            .map(|detail| {
                (
                    detail.path.as_str(),
                    detail.message == COMPUTED_PATH_MESSAGE,
                )
            })
            .collect();

        assert_eq!(
            told,
            [
                ("definition.components.0.calculate", false),
                ("definition.components.1.calculate", true),
                ("definition.components.2.components.0.calculate", false),
                ("definition.components.3.calculate", false),
            ]
        );
    }

    // -- A display reading the whole record as an empty path (#941, D-147 A) --

    /// The `var` operands that read the whole record through an empty path.
    /// On a data field each is a self-edge, refused at save as a cycle; on a
    /// component that is no node of the graph, nothing but the publish sees it.
    fn empty_path_operands() -> [Value; 3] {
        [json!(""), json!([""]), json!(["", 0])]
    }

    /// A display whose `calculate` is `calculate`.
    fn display(calculate: Value) -> Value {
        json!({"id": "n", "role": "display", "type": "paragraph", "calculate": calculate})
    }

    /// **#941 AC-49-7, the probe**, as AC-48-4's. `""` and `[""]` answer the
    /// whole record, and so does `["", X]`: the empty path never misses, so
    /// the default is not taken and the read is the whole record still.
    #[test]
    fn each_empty_path_operand_evaluates_to_the_whole_record() {
        let evaluator = crate::modules::rad::evaluator::RuleEvaluator::new();
        let record = json!({"a": 1, "b": "two"});

        for operand in empty_path_operands().into_iter().chain([json!(["", "a"])]) {
            let read = json!({"var": operand});

            assert_eq!(
                evaluator
                    .evaluate(&read, &record)
                    .expect("the read evaluates"),
                record,
                "{operand}"
            );
        }
    }

    /// **#941 AC-49-1, AC-49-3 and AC-49-7.** On a display and on a layout,
    /// every position the scope walk reads is refused, at its own path, with
    /// the whole-record message: the expression itself, an iterator's source,
    /// a `var` default and `reduce`'s initial value. An iterator's body, where
    /// `""` is the element, is not.
    #[test]
    fn a_publish_refuses_a_display_reading_the_whole_record_as_an_empty_path() {
        for operand in empty_path_operands() {
            let read = json!({"var": operand});
            let sources = ITERATORS
                .iter()
                .map(|&iterator| json!({iterator: [read, {"var": "qty"}, 0]}));
            let others = [
                read.clone(),
                json!({"+": [1, {"*": [2, read]}]}),
                json!({"var": ["a", read]}),
                json!({"var": [0, read]}),
                json!({"reduce": [{"var": "rows"}, {"var": "current"}, read]}),
            ];

            for expression in sources.chain(others) {
                let mut panel = json!({"id": "f", "role": "layout", "type": "fieldset"});
                panel["components"] = json!([]);
                panel["calculate"] = expression.clone();

                assert_eq!(
                    refused_whole_at(&definition(vec![
                        plain("a"),
                        display(expression.clone()),
                        panel
                    ])),
                    [
                        "definition.components.1.calculate",
                        "definition.components.2.calculate",
                    ],
                    "{expression}"
                );
            }

            for &iterator in ITERATORS {
                let body = json!({iterator: [{"var": "rows"}, read, 0]});

                assert!(
                    computed_path_errors(&definition(vec![display(body.clone())])).is_empty(),
                    "{body}"
                );
            }
        }
    }

    /// **#941 AC-49-4 and AC-49-5.** A display's `conditional` reading `""` is
    /// no cycle and still publishes, and a save is told nothing of either: the
    /// refusal is the publish's own, so a draft may hold it.
    #[test]
    fn an_empty_path_on_a_display_is_a_publish_refusal_of_its_calculate_only() {
        for operand in empty_path_operands() {
            let read = json!({"var": operand});
            let mut shown = display(json!({"var": "a"}));
            shown["conditional"] = json!({"action": "show", "logic": {"!!": [read]}});

            assert!(
                computed_path_errors(&definition(vec![plain("a"), shown])).is_empty(),
                "{operand}"
            );
            assert!(
                definition_errors(&definition(vec![plain("a"), display(read)])).is_empty(),
                "{operand}"
            );
        }
    }

    /// **#941 AC-49-6.** On a data field the same read is still the self-loop a
    /// save refuses, which the publish meets first and stops at: it runs this
    /// check only over a definition that is valid.
    #[test]
    fn an_empty_path_on_a_data_field_is_still_a_cycle_at_save() {
        for operand in empty_path_operands() {
            let details = definition_errors(&definition(vec![
                plain("a"),
                field("t", json!({"+": [{"var": operand}, 1]})),
            ]));

            assert_eq!(codes(&details), [CALCULATION_CYCLE], "{operand}");
        }
    }

    // -- Every role's operators against the registries (#948, D-149 A) -----

    const UNREGISTERED: &str = "OPERATOR_NOT_REGISTERED";

    /// An operator no registry approves, each a probe AC-50-2 names.
    fn unregistered() -> [Value; 2] {
        [json!({"Var": ""}), json!({"datetime": ["2026-08-25"]})]
    }

    /// A component of a role that is not `data`, holding no expression.
    fn of_role(role: &str) -> Value {
        match role {
            "display" => json!({"id": "n", "role": "display", "type": "paragraph"}),
            "layout" => json!({"id": "f", "role": "layout", "type": "fieldset", "components": []}),
            _ => json!({"id": "go", "role": "action", "type": "button", "action": "submit"}),
        }
    }

    /// The same, shown while `logic` holds.
    fn shown_when(role: &str, logic: Value) -> Value {
        let mut component = of_role(role);
        component["conditional"] = json!({"action": "show", "logic": logic});
        component
    }

    /// What a save refuses in `document`, as `(path, code)`.
    fn refusals(document: &Value) -> Vec<(String, String)> {
        definition_errors(document)
            .into_iter()
            .map(|detail| (detail.path, detail.code))
            .collect()
    }

    fn refused(path: &str, code: &str) -> Vec<(String, String)> {
        vec![(path.to_owned(), code.to_owned())]
    }

    /// **#948 AC-50-2.** A display's `calculate` meets the Calculation Rule
    /// Registry at save, as a data field's does.
    #[test]
    fn a_display_calculate_meets_the_calculation_registry_at_save() {
        for expression in unregistered() {
            let document = definition(vec![plain("a"), display(expression.clone())]);

            assert_eq!(
                refusals(&document),
                refused("definition.components.1.calculate", UNREGISTERED),
                "{expression}"
            );
        }
    }

    /// **#948 AC-50-3.** A display's, a layout's and an action's `conditional`
    /// meets the floor at save; the floor's own operators pass.
    #[test]
    fn a_non_data_conditional_meets_the_conditional_floor_at_save() {
        let floor = json!({"and": [{">": [{"var": "a"}, 1]}, {"in": ["x", ["x", "y"]]}]});

        for role in ["display", "layout", "action"] {
            for logic in unregistered() {
                let document = definition(vec![plain("a"), shown_when(role, logic.clone())]);

                assert_eq!(
                    refusals(&document),
                    refused("definition.components.1.conditional.logic", UNREGISTERED),
                    "{role}: {logic}"
                );
            }

            let document = definition(vec![plain("a"), shown_when(role, floor.clone())]);

            assert!(refusals(&document).is_empty(), "{role}");
        }
    }

    /// **#948 AC-50-4.** Every §4.3.1 position: a `components` panel, a
    /// `columns` slot, a `tabs` slot and a row template, one detail each at
    /// its own path, in document order.
    #[test]
    fn a_non_data_operator_is_refused_in_every_position_at_its_own_path() {
        let bad = || json!({"datetime": ["2026-08-25"]});
        let panel = |children: Vec<Value>| json!({"id": "p", "role": "layout", "type": "fieldset", "components": children});
        let document = definition(vec![
            panel(vec![plain("a"), display(bad())]),
            json!({"id": "c", "role": "layout", "type": "columns", "columns": [
                {"components": []},
                {"components": [shown_when("display", bad())]},
            ]}),
            json!({"id": "t", "role": "layout", "type": "tabs", "tabs": [
                {"label": "One", "components": [shown_when("layout", bad())]},
            ]}),
            json!({"id": "g", "role": "data", "type": "datagrid", "key": "rows", "label": "Rows",
                   "validation": {"type": "array"},
                   "components": [plain("q"), panel(vec![shown_when("action", bad())])]}),
        ]);
        let paths: Vec<String> = refusals(&document)
            .into_iter()
            .map(|(path, code)| {
                assert_eq!(code, UNREGISTERED, "{path}");
                path
            })
            .collect();

        assert_eq!(
            paths,
            [
                "definition.components.0.components.1.calculate",
                "definition.components.1.columns.1.components.0.conditional.logic",
                "definition.components.2.tabs.0.components.0.conditional.logic",
                "definition.components.3.components.1.components.0.conditional.logic",
            ]
        );
    }

    /// **#948 AC-50-7.** Name for name: every `CALCULATE_OPERATORS` entry in a
    /// display's `calculate`, every `CONDITIONAL_OPERATORS` entry in each
    /// non-data `conditional`, and the names each refuses. `sum` keeps its
    /// D-22 arity refusal on a display.
    #[test]
    fn a_non_data_component_meets_each_registry_name_for_name() {
        let argument = |op: &str| {
            if op == "sum" {
                json!([[1, 2]])
            } else {
                json!([{"var": "a"}, 1])
            }
        };
        let calculate = "definition.components.1.calculate";
        let logic = "definition.components.1.conditional.logic";

        for &op in CALCULATE_OPERATORS {
            let document = definition(vec![plain("a"), display(json!({op: argument(op)}))]);

            assert!(refusals(&document).is_empty(), "{op}");
        }

        for op in ["cat", "==", "log"] {
            let document = definition(vec![plain("a"), display(json!({op: [1, 2]}))]);

            assert_eq!(
                refusals(&document),
                refused(calculate, UNREGISTERED),
                "{op}"
            );
        }

        for role in ["display", "layout", "action"] {
            for &op in CONDITIONAL_OPERATORS {
                let document = definition(vec![
                    plain("a"),
                    shown_when(role, json!({op: argument(op)})),
                ]);

                assert!(refusals(&document).is_empty(), "{role}: {op}");
            }

            for op in ["log", "datetime", "ext-math", "flagd"] {
                let document = definition(vec![plain("a"), shown_when(role, json!({op: [1]}))]);

                assert_eq!(
                    refusals(&document),
                    refused(logic, UNREGISTERED),
                    "{role}: {op}"
                );
            }
        }

        let document = definition(vec![
            plain("a"),
            display(json!({"sum": [{"var": "a"}, {"var": "a"}]})),
        ]);

        assert_eq!(
            refusals(&document),
            refused(calculate, "SUM_TAKES_ONE_ARRAY")
        );
    }

    /// **#948 AC-50-8.** A data field is told once per bad operator, at the
    /// top level, in a panel and in a row, and the message names the operator
    /// and claims no loop; the property is the path's last segment.
    #[test]
    fn a_data_field_is_refused_once_per_operator_wherever_it_sits() {
        let bad = |key: &str| {
            let mut component = field(key, json!({"datetime": ["2026-08-25"]}));
            component["conditional"] = json!({"action": "show", "logic": {"flagd": ["x"]}});
            component
        };
        let document = definition(vec![
            bad("t"),
            json!({"id": "p", "role": "layout", "type": "fieldset", "components": [bad("u")]}),
            json!({"id": "g", "role": "data", "type": "datagrid", "key": "rows", "label": "Rows",
                   "validation": {"type": "array"}, "components": [bad("t")]}),
        ]);
        let details = definition_errors(&document);
        let paths: Vec<&str> = details.iter().map(|detail| detail.path.as_str()).collect();

        assert_eq!(
            paths,
            [
                "definition.components.0.calculate",
                "definition.components.0.conditional.logic",
                "definition.components.1.components.0.calculate",
                "definition.components.1.components.0.conditional.logic",
                "definition.components.2.components.0.calculate",
                "definition.components.2.components.0.conditional.logic",
            ]
        );

        for detail in &details {
            let operator = if detail.path.ends_with("calculate") {
                "`datetime`"
            } else {
                "`flagd`"
            };

            assert_eq!(detail.code, UNREGISTERED);
            assert!(detail.message.contains(operator), "{}", detail.message);
            assert!(!detail.message.contains("loop"), "{}", detail.message);
        }
    }

    /// **#948 AC-50-9.** The catalogue holds data components only, whatever
    /// the non-data components around them carry, and orders them as before.
    #[test]
    fn the_catalogue_still_holds_data_components_only() {
        let mut panel = shown_when("layout", json!({"datetime": ["2026-08-25"]}));
        panel["components"] = json!([field("b", json!({"+": [{"var": "a"}, 1]}))]);
        let components = vec![
            display(json!({"datetime": ["2026-08-25"]})),
            panel,
            shown_when("action", json!({"var": "b"})),
            plain("a"),
        ];
        let refs: Vec<&Value> = components.iter().collect();
        let catalogue = ScopeCatalogue::of(&refs, "");
        let held: Vec<&str> = catalogue.entries.iter().map(|entry| entry.key).collect();

        assert_eq!(held, ["b", "a"]);
        assert_eq!(ordered(&components), ["a", "b"]);
    }

    // -- The definition gate -----------------------------------------------

    #[test]
    fn refuses_a_cyclic_definition_at_the_definition_level() {
        let details = definition_errors(&definition(vec![
            field("a", json!({"+": [{"var": "b"}, 1]})),
            field("b", json!({"+": [{"var": "a"}, 1]})),
        ]));

        assert_eq!(codes(&details), [CALCULATION_CYCLE]);
        assert!(details[0].message.contains("`a`"));
        assert!(details[0].message.contains("`b`"));
        assert_eq!(details[0].path, "definition.components.0");
    }

    #[test]
    fn finds_a_cycle_inside_a_row_template() {
        // A row is its own record, so its loop is its own loop — and one that a
        // graph over the top-level scope alone would never see.
        let details = definition_errors(&definition(vec![json!({
            "id": "lines", "role": "data", "type": "datagrid", "key": "line_items",
            "label": "Lines", "validation": {"type": "array"},
            "components": [
                field("x", json!({"var": "y"})),
                field("y", json!({"var": "x"})),
            ]
        })]));

        assert_eq!(codes(&details), [CALCULATION_CYCLE]);
        assert_eq!(details[0].path, "definition.components.0.components.0");
    }

    #[test]
    fn a_row_key_does_not_join_a_top_level_cycle_of_the_same_name() {
        // `quantity` at the top level and `quantity` in a row are two fields.
        // One graph over both would put them on the same node and refuse a
        // definition that is fine.
        let details = definition_errors(&definition(vec![
            field("quantity", json!({"+": [{"var": "base"}, 1]})),
            plain("base"),
            json!({
                "id": "lines", "role": "data", "type": "datagrid", "key": "line_items",
                "label": "Lines", "validation": {"type": "array"},
                "components": [plain("quantity"), field("total", json!({"var": "quantity"}))]
            }),
        ]));

        assert!(details.is_empty(), "{details:?}");
    }

    /// **[#391] AC1 and AC5.** The pattern that cannot compile is refused, and
    /// the one beside it that can is not — one component cannot tell *refused
    /// because uncompilable* from *refused for any reason at all*.
    ///
    /// **Seen red, 2026-09-09**, twice and at different depths: removing the
    /// `check_patterns(entry, details)` call from `check_scope`, which reddens
    /// all five of these tests, and `refuse_pattern` skipping its compile check,
    /// which reddens the four about compiling and leaves the class one green.
    /// **The second is the one that matters** — it lands on the branch this test
    /// names rather than on the call site every pattern test shares.
    ///
    /// [#391]: https://github.com/sujanto-gaws/kelir/issues/391
    #[test]
    fn refuses_a_regex_pattern_this_backend_cannot_compile() {
        let mut lookahead = plain("password");
        lookahead["rules"] = json!([{
            "rule": "regex", "scope": "both",
            "params": {"pattern": "(?=.*[A-Z])[A-Za-z]{8,}"},
            "message": "m",
        }]);

        // The second subject: a pattern this crate builds happily.
        let mut ordinary = plain("reference");
        ordinary["rules"] = json!([{
            "rule": "regex", "scope": "both",
            "params": {"pattern": "^[A-Z]{2}-[0-9]{4}$"},
            "message": "m",
        }]);

        let details = definition_errors(&definition(vec![lookahead, ordinary]));

        assert_eq!(codes(&details), [PATTERN_NOT_COMPILABLE]);
        assert_eq!(
            details[0].path,
            "definition.components.0.rules.0.params.pattern"
        );
        assert!(details[0].message.contains("password"));
        // The crate's own diagnosis, which is the half that says what to do.
        assert!(
            details[0].message.contains("look-around"),
            "the refusal should carry the compiler's reason: {}",
            details[0].message
        );
    }

    /// **§5's `validation.pattern` is the same defect one keyword over**, and
    /// is evaluated by the same `matches_pattern` at submit.
    #[test]
    fn refuses_an_uncompilable_pattern_in_the_validation_keyword() {
        let mut component = plain("code");
        component["validation"] = json!({"pattern": "[unterminated"});

        let ordinary = plain("untouched");

        let details = definition_errors(&definition(vec![component, ordinary]));

        assert_eq!(codes(&details), [PATTERN_NOT_COMPILABLE]);
        assert_eq!(
            details[0].path,
            "definition.components.0.validation.pattern"
        );
    }

    /// **[#391] AC2.** The silent half: it compiles on both sides and means
    /// different things.
    ///
    /// **Seen red, 2026-09-09**: `unpinned_class` returning `None` always.
    #[test]
    fn refuses_a_bare_character_class_and_accepts_the_pinned_one() {
        let mut bare = plain("quantity");
        bare["validation"] = json!({"pattern": r"^\d{3}$"});

        // The second subject, and the fix the message names.
        let mut pinned = plain("also_quantity");
        pinned["validation"] = json!({"pattern": "^[0-9]{3}$"});

        let details = definition_errors(&definition(vec![bare, pinned]));

        assert_eq!(codes(&details), [PATTERN_CLASS_NOT_PINNED]);
        assert_eq!(
            details[0].path,
            "definition.components.0.validation.pattern"
        );
        assert!(details[0].message.contains("[0-9]"));
    }

    /// **[#413] AC2.** The three constructs Sprint 16 left open, each refused
    /// at the seam a bare `\d` already was.
    ///
    /// `caf\b` matches `café` in the browser and not here; `[[:digit:]]` and
    /// `\p{Nd}` are the same defect in the other direction, and ECMA-262 has no
    /// syntax for either. All three were stored with a `201`.
    ///
    /// **A second subject in every case** ([coding standard] §2.9): the
    /// portable spelling each message names sits beside the refused one, so the
    /// test cannot pass by refusing everything.
    ///
    /// **Seen red, 2026-09-13**: `divergent_construct` returning `None` for
    /// every arm but `Class` reddens all three assertions.
    ///
    /// [#413]: https://github.com/sujanto-gaws/kelir/issues/413
    /// [coding standard]: ../../../../../docs/standards/01.%20Coding%20Standard.md
    #[test]
    fn refuses_the_three_constructs_that_still_decided_one_input_two_ways() {
        // `\b` — the sharpest, because it is ordinary and has no rewrite.
        let mut boundary = plain("name");
        boundary["validation"] = json!({"pattern": r"caf\b"});
        let mut spelled_out = plain("also_name");
        spelled_out["validation"] = json!({"pattern": "(^|[^A-Za-z0-9_])caf"});

        let details = definition_errors(&definition(vec![boundary, spelled_out]));
        assert_eq!(codes(&details), [PATTERN_CONSTRUCT_NOT_PORTABLE]);
        assert_eq!(
            details[0].path,
            "definition.components.0.validation.pattern"
        );

        // A POSIX bracket expression, which the browser reads as a literal set.
        let mut posix = plain("quantity");
        posix["validation"] = json!({"pattern": "^[[:digit:]]+$"});
        let mut pinned = plain("also_quantity");
        pinned["validation"] = json!({"pattern": "^[0-9]+$"});

        let details = definition_errors(&definition(vec![posix, pinned]));
        assert_eq!(codes(&details), [PATTERN_CLASS_NOT_PINNED]);
        assert!(details[0].message.contains("POSIX"));

        // A Unicode property, which the browser reads only under the `u` flag.
        let mut property = plain("digits");
        property["validation"] = json!({"pattern": r"^\p{Nd}+$"});
        let mut also_pinned = plain("also_digits");
        also_pinned["validation"] = json!({"pattern": "^[0-9]+$"});

        let details = definition_errors(&definition(vec![property, also_pinned]));
        assert_eq!(codes(&details), [PATTERN_CLASS_NOT_PINNED]);
        assert!(details[0].message.contains("`u` flag"));
    }

    /// **[#413]'s second defect: the refusal explained itself wrongly.**
    ///
    /// One message served `\d`, `\w` and `\s` — *ECMA-262's classes are ASCII
    /// and this crate's are Unicode* — and ended *write `[0-9]` rather than
    /// `\d`* whatever the author had written.
    ///
    /// **For `\s` both halves were wrong.** ECMA-262's `\s` is Unicode
    /// whitespace, not ASCII; the two sets differ at exactly U+0085 and U+FEFF,
    /// in opposite directions. And `[0-9]` is not a remedy for a whitespace
    /// class — an author who trusted the message would have narrowed the
    /// browser as well as the server, so a pasted no-break space stopped
    /// counting as whitespace on both sides where both had counted it.
    ///
    /// **Seen red, 2026-09-13**: restoring the single shared message reddens
    /// the two `\s` assertions — which is the defect itself rather than a
    /// stand-in for it.
    ///
    /// [#413]: https://github.com/sujanto-gaws/kelir/issues/413
    #[test]
    fn each_character_class_is_refused_with_its_own_reason() {
        let message_for = |pattern: &str| {
            let mut component = plain("f");
            component["validation"] = json!({ "pattern": pattern });
            let details = definition_errors(&definition(vec![component]));
            assert_eq!(details.len(), 1, "`{pattern}` earned one detail");
            details[0].message.clone()
        };

        let digits = message_for(r"^\d+$");
        assert!(digits.contains("ASCII `0-9`"), "{digits}");
        assert!(digits.contains("[0-9]"), "{digits}");

        let word = message_for(r"^\w+$");
        assert!(word.contains("[A-Za-z0-9_]"), "{word}");

        let space = message_for(r"^\s+$");
        assert!(
            space.contains("U+0085") && space.contains("U+FEFF"),
            "the `\\s` message names the two characters that differ: {space}"
        );
        assert!(
            !space.contains("ASCII"),
            "the `\\s` message must not call either side ASCII: {space}"
        );
        assert!(
            !space.contains("[0-9]"),
            "the `\\s` message must not offer a digit class as the remedy: {space}"
        );
    }

    /// **[#466]: a negated class is not its positive class, and its reason
    /// must not be.**
    ///
    /// #451 matched `'d' | 'D'`, `'w' | 'W'` and gave every other class `\s`'s
    /// text, so `^\D+$` was told `١٢٣` *fails in the browser and passes here*
    /// — the reverse — and to write `[0-9]`, the complement of what it wrote.
    /// `^\W+$` got `[A-Za-z0-9_]`, `^\S$` was told to write out the characters
    /// it treats as **space**, and `caf\B` was explained with `caf\b`.
    ///
    /// **A second subject in every case** ([coding standard] §2.9): the remedy
    /// each message names is written beside the refused pattern and must store,
    /// so the test cannot pass by refusing everything. **And each message is
    /// checked for the positive class's words**, which is the defect itself.
    ///
    /// **Seen red, 2026-09-17, twice.** Restoring #451's `'d' | 'D'` and
    /// `'w' | 'W'` arms, with `\S` falling to the `\s` arm, reddens the test
    /// at `\D`'s reason, its first assertion. Letting `\B` fall to `\b`'s arm
    /// reddens it at `\B`'s reason.
    ///
    /// [#466]: https://github.com/sujanto-gaws/kelir/issues/466
    /// [coding standard]: ../../../../../docs/standards/01.%20Coding%20Standard.md
    #[test]
    fn each_negated_construct_is_refused_with_its_own_reason() {
        let refused_beside = |pattern: &str, remedy: &str| {
            let mut refused = plain("f");
            refused["validation"] = json!({ "pattern": pattern });
            let mut written_out = plain("g");
            written_out["validation"] = json!({ "pattern": remedy });

            let details = definition_errors(&definition(vec![refused, written_out]));
            assert_eq!(
                details.len(),
                1,
                "`{pattern}` is refused and `{remedy}` stores: {details:?}"
            );
            assert_eq!(
                details[0].path,
                "definition.components.0.validation.pattern"
            );
            (details[0].code.clone(), details[0].message.clone())
        };

        let (code, not_digits) = refused_beside(r"^\D+$", "^[^0-9]+$");
        assert_eq!(code, PATTERN_CLASS_NOT_PINNED);
        assert!(
            not_digits.contains("passes `^\\D+$` in the browser and fails here"),
            "{not_digits}"
        );
        assert!(not_digits.contains("[^0-9]"), "{not_digits}");
        assert!(
            !not_digits.contains("fails in the browser and passes here"),
            "{not_digits}"
        );
        assert!(
            !not_digits.contains("Write the class out: `[0-9]`"),
            "{not_digits}"
        );
        // #531: the limit claims no agreement, in any wording (D-88). Seen
        // red, 2026-09-24: with `so this settles the class` put back into the
        // limit.
        assert!(
            not_digits.contains("is not a claim that the browser and this server agree"),
            "the negated remedy disclaims agreement: {not_digits}"
        );
        for claim in ["settles", "outside the BMP"] {
            assert!(!not_digits.contains(claim), "{claim}: {not_digits}");
        }

        // The `\W` and `\S` remedies are negated too, and say the same (#531).
        // Seen red, 2026-09-25 (Sprint 20 mutation campaign): the limit
        // dropped from the `\W` reason, and separately from the `\S` one.
        let (_, not_word_limit) = refused_beside(r"^\W+$", "^[^A-Za-z0-9_]+$");
        let (_, not_space_limit) = refused_beside(r"^\S$", r"^[^ \t\r\n]$");
        for negated in [&not_word_limit, &not_space_limit] {
            assert!(
                negated.contains("is not a claim that the browser and this server agree"),
                "the negated remedy disclaims agreement: {negated}"
            );
            for claim in ["settles", "outside the BMP"] {
                assert!(!negated.contains(claim), "{claim}: {negated}");
            }
        }

        let (code, not_word) = refused_beside(r"^\W+$", "^[^A-Za-z0-9_]+$");
        assert_eq!(code, PATTERN_CLASS_NOT_PINNED);
        assert!(not_word.contains("[^A-Za-z0-9_]"), "{not_word}");
        assert!(
            !not_word.contains("Write the class out: `[A-Za-z0-9_]`"),
            "{not_word}"
        );

        let (code, not_space) = refused_beside(r"^\S$", r"^[^ \t\r\n]$");
        assert_eq!(code, PATTERN_CLASS_NOT_PINNED);
        assert!(
            not_space.contains("should not treat as space"),
            "{not_space}"
        );
        assert!(not_space.contains("wider than either side"), "{not_space}");
        assert!(!not_space.contains("should treat as space"), "{not_space}");
        assert!(!not_space.contains("narrower"), "{not_space}");

        let (code, not_boundary) = refused_beside(r"caf\B", "caf[A-Za-z0-9_]");
        assert_eq!(code, PATTERN_CONSTRUCT_NOT_PORTABLE);
        assert!(
            not_boundary.contains("`caf\\B` does not match `café` in the browser"),
            "{not_boundary}"
        );
        assert!(!not_boundary.contains("caf\\b"), "{not_boundary}");
        assert!(
            !not_boundary.contains("(^|[^A-Za-z0-9_])"),
            "{not_boundary}"
        );
    }

    /// **[#553]: no class arm says its remedy makes the two sides match.**
    ///
    /// #531's *Done when* asked that no reason text say a remedy *settles*,
    /// *agrees* or makes the sides match, and #538 tested the negated arms
    /// only. The `\w` arm kept *which is what the browser was already doing*,
    /// and under `i` its remedy splits at `ſ` and `K` (record 19 finding 3).
    /// So this reads **every** class arm, and allows the word *agree* only
    /// inside the disclaimer that denies it. `\w` and `\W` must carry that
    /// disclaimer. It read each arm under `""`, `i`, `u` and `iu` until #944
    /// took the flags out of `divergence_reason`, whose class arms never read
    /// them.
    ///
    /// **Seen red, 2026-09-25**: with `, which is what the browser was already
    /// doing` put back after the `\w` remedy, at the `\w` arm.
    ///
    /// [#553]: https://github.com/sujanto-gaws/kelir/issues/553
    #[test]
    fn no_class_remedy_claims_the_browser_and_server_agree() {
        const DISCLAIMER: &str =
            "This remedy is not a claim that the browser and this server agree";

        for class in ['d', 'D', 'w', 'W', 's', 'S'] {
            let (_, reason) = divergence_reason(&DivergentConstruct::Class(class));
            let without_disclaimer = reason.replace(DISCLAIMER, "");

            for claim in [
                "what the browser was already doing",
                "already doing",
                "settles",
                "agree",
                "the same as the browser",
            ] {
                assert!(
                    !without_disclaimer.contains(claim),
                    "`\\{class}` claims `{claim}`: {reason}"
                );
            }

            if matches!(class, 'w' | 'W') {
                assert!(
                    reason.contains(DISCLAIMER),
                    "`\\{class}`'s remedy disclaims agreement: {reason}"
                );
            }
        }
    }

    /// **[#466]: `\p{…}` under the `u` flag was refused for lacking the flag.**
    ///
    /// The message said *ECMA-262 reads `\p{…}` only under the `u` flag, which
    /// this rule does not carry* to a rule that carried it. #466 gave the `u`
    /// case a reason of its own: under `u` both sides read a property, and
    /// they accept different spellings — `\p{nd}` and `\pN` compile here and
    /// throw in the browser (probed 2026-09-17, node v24.15.0 against `regex`
    /// 1.13.1).
    ///
    /// **Retargeted by [#944] criterion 10**: `u` is no longer `flags` that
    /// store, so under it the rule is refused once, at `params.flags`, and the
    /// pattern is not judged under it. Under every `flags` that stores, the
    /// rule does not carry `u`, and `\p{…}` keeps the flag reason.
    ///
    /// [#466]: https://github.com/sujanto-gaws/kelir/issues/466
    /// [#944]: https://github.com/sujanto-gaws/kelir/issues/944
    #[test]
    fn a_unicode_property_is_refused_for_the_reason_its_flags_make_true() {
        let details_for = |flags: &str| {
            let mut component = plain("digits");
            component["rules"] = json!([{
                "rule": "regex", "scope": "both",
                "params": {"pattern": r"^\p{Nd}+$", "flags": flags},
                "message": "Digits only.",
            }]);
            let details = definition_errors(&definition(vec![component]));
            assert_eq!(details.len(), 1, "flags `{flags}`: {details:?}");
            (
                details[0].code.clone(),
                details[0].path.clone(),
                details[0].message.clone(),
            )
        };

        let (code, path, _) = details_for("u");
        assert_eq!(code, RULE_PARAM_INVALID);
        assert_eq!(path, "definition.components.0.rules.0.params.flags");

        for flags in ["", "i", "ims"] {
            let (code, _, message) = details_for(flags);
            assert_eq!(code, PATTERN_CLASS_NOT_PINNED, "{flags:?}");
            assert!(
                message.contains("which this rule does not carry"),
                "{flags:?}: {message}"
            );
        }
    }

    /// **An escaped backslash is not an escape.** `\d` is a literal
    /// backslash and a literal `d`, and refusing it would refuse a pattern that
    /// is portable — the scan consuming the character after every backslash is
    /// what keeps the two apart.
    #[test]
    fn an_escaped_backslash_before_d_is_not_a_character_class() {
        let mut component = plain("windows_path");
        component["validation"] = json!({"pattern": r"^C:\\dir$"});

        let details = definition_errors(&definition(vec![component]));

        assert!(
            details.is_empty(),
            "an escaped backslash should not read as a class: {details:?}"
        );
    }

    /// **The compile refusal returns alone.** A pattern the parser rejected
    /// cannot be scanned for a class without guessing at text it would not
    /// accept, so the two codes never arrive together for one pattern.
    #[test]
    fn a_pattern_that_is_both_uncompilable_and_unpinned_reports_only_the_first() {
        let mut component = plain("password");
        component["validation"] = json!({"pattern": r"(?=.*\d)x"});

        let details = definition_errors(&definition(vec![component]));

        assert_eq!(codes(&details), [PATTERN_NOT_COMPILABLE]);
    }

    /// **[#604] AC1 at the unit: both shapes, in both places a pattern sits.**
    ///
    /// **The second subject is the group of more than one item**
    /// ([coding standard] §2.9), the edge the product owner kept open on
    /// 2026-10-30: `([a-z]+\.)+` stores beside each refused pattern, so the
    /// test cannot pass by refusing every repeated group that holds a repeat.
    ///
    /// [#604]: https://github.com/sujanto-gaws/kelir/issues/604
    /// [coding standard]: ../../../../../docs/standards/01.%20Coding%20Standard.md
    #[test]
    fn refuses_a_backtracking_shape_and_not_a_group_of_more_than_one_item() {
        for (pattern, found) in [
            ("^(a+)+$", "is itself repeated without one"),
            ("(?:[a-z]|[a-z0-9])*$", "alternatives are separated by `|`"),
        ] {
            let mut rule = plain("handle");
            rule["rules"] = json!([{
                "rule": "regex", "scope": "client",
                "params": {"pattern": pattern},
                "message": "m",
            }]);
            let mut keyword = plain("alias");
            keyword["validation"] = json!({ "pattern": pattern });
            let mut labels = plain("domain");
            labels["validation"] = json!({"pattern": r"^([a-z0-9-]+\.)+[a-z]{2,}$"});

            let details = definition_errors(&definition(vec![rule, keyword, labels]));

            assert_eq!(
                codes(&details),
                [PATTERN_BACKTRACKING_SHAPE, PATTERN_BACKTRACKING_SHAPE],
                "`{pattern}`: {details:?}"
            );
            assert_eq!(
                details[0].path,
                "definition.components.0.rules.0.params.pattern"
            );
            assert_eq!(details[0].rule, "regex");
            assert_eq!(
                details[1].path,
                "definition.components.1.validation.pattern"
            );
            assert_eq!(details[1].rule, "pattern");
            for detail in &details {
                assert!(detail.message.contains(found), "{}", detail.message);
                assert!(detail.message.contains(pattern), "{}", detail.message);
            }
        }
    }

    /// **[#604]: a pattern both divergent and backtracking reports the
    /// divergence alone**, as one both uncompilable and unpinned reports only
    /// the first. `(\w*)*` is in #604's own list of shapes; its `\w` is the
    /// rewrite an author has to make first.
    ///
    /// [#604]: https://github.com/sujanto-gaws/kelir/issues/604
    #[test]
    fn a_pattern_that_is_both_divergent_and_backtracking_reports_only_the_divergence() {
        let mut component = plain("handle");
        component["validation"] = json!({"pattern": r"(\w*)*"});

        let details = definition_errors(&definition(vec![component]));

        assert_eq!(codes(&details), [PATTERN_CLASS_NOT_PINNED]);
    }

    /// **[#604] AC3: the refusal claims nothing about what the check accepts.**
    ///
    /// Retrospective 17's second action and D-88's stopping rule: a claim that
    /// a pattern is fine is the kind a probe splits. So every shape's message
    /// carries the limit, and none uses a word that would make the accepted
    /// pattern, or the rewrite offered, a promise about time.
    #[test]
    fn no_backtracking_refusal_claims_what_it_accepts_is_quick() {
        for shape in [
            BacktrackingShape::RepeatedQuantifier,
            BacktrackingShape::RepeatedAlternation,
        ] {
            let reason = backtracking_reason(shape);

            assert!(
                reason.contains(
                    "This check refuses this shape and says nothing about any other pattern"
                ),
                "{shape:?} carries the limit: {reason}"
            );
            assert!(reason.contains("exponential time"), "{reason}");

            let lowered = reason.to_lowercase();
            for claim in ["safe", "linear", "fast", "guarantee", "quick", "efficient"] {
                assert!(
                    !lowered.contains(claim),
                    "{shape:?} claims `{claim}`: {reason}"
                );
            }
        }
    }

    /// **[#604]: the refusal says what the shape it found may cost, apart from
    /// the limit.** The limit also says *exponential time*, about the patterns
    /// the check accepts, so a message that lost its own sentence about the
    /// refused shape still passed the test above (the row's `test-engineer`
    /// gate, 2026-10-30).
    ///
    /// **Not only on a value that does not match**, which the sentence used to
    /// say: an unanchored pattern can take as long on one that does. The gate
    /// measured `(?:[a-z]|[a-z0-9])*$` answering `true` after 21.8 s on 28
    /// characters.
    #[test]
    fn a_backtracking_refusal_says_some_values_may_take_a_browser_exponential_time() {
        for shape in [
            BacktrackingShape::RepeatedQuantifier,
            BacktrackingShape::RepeatedAlternation,
        ] {
            let reason = backtracking_reason(shape);

            assert!(
                reason.contains(
                    "on some values, whether they match or not, a browser may take exponential \
                     time"
                ),
                "{shape:?}: {reason}"
            );
            assert!(!reason.contains("does not match"), "{shape:?}: {reason}");
        }
    }

    /// **AC1**: the Validation Rule Registry half of the catalogue.
    #[test]
    fn refuses_a_rule_name_no_registry_declares() {
        let mut component = plain("password");
        component["rules"] = json!([{"rule": "looksNice", "scope": "both", "message": "m"}]);

        let details = definition_errors(&definition(vec![component]));

        assert_eq!(codes(&details), [RULE_NOT_REGISTERED]);
        assert_eq!(details[0].path, "definition.components.0.rules.0");
        assert!(details[0].message.contains("looksNice"));
        assert!(details[0].message.contains("password"));
    }

    #[test]
    fn accepts_a_rule_name_the_registry_declares() {
        let mut component = plain("confirm");
        component["rules"] = json!([{"rule": "matchesField", "scope": "both", "params": {"target": "a"},
                    "message": "m"}]);

        assert!(definition_errors(&definition(vec![component, plain("a")])).is_empty());
    }

    /// A `server`-scoped rule this build does not enforce is *registered*, and
    /// the catalogue's question at publish is membership rather than
    /// enforcement. Refusing it here would make a definition unpublishable for
    /// a gap the submit path already reports against the right moment.
    #[test]
    fn a_registered_rule_this_build_does_not_enforce_still_publishes() {
        let mut component = plain("code");
        component["rules"] = json!([{"rule": "unique", "scope": "server", "message": "m"}]);

        assert!(definition_errors(&definition(vec![component])).is_empty());
    }

    /// **AC1**: the Calculation Rule Registry half, reached through the
    /// catalogue rather than through the meta-schema walk — which is what makes
    /// the two halves one gate.
    #[test]
    fn refuses_an_operator_no_registry_declares() {
        let details = definition_errors(&definition(vec![field("a", json!({"flagd": ["x"]}))]));

        assert_eq!(codes(&details), ["OPERATOR_NOT_REGISTERED"]);
        assert!(details[0].message.contains("flagd"));
        assert_eq!(details[0].path, "definition.components.0.calculate");
    }

    #[test]
    fn a_definition_that_is_not_a_document_is_left_to_the_meta_schema() {
        assert!(definition_errors(&json!({"nope": true})).is_empty());
    }

    // -- The required parameters ([#722]) ----------------------------------
    //
    // [#722]: https://github.com/sujanto-gaws/kelir/issues/722

    /// `component` carrying one rule, with `params` as given.
    fn with_rule(mut component: Value, rule: &str, params: Value) -> Value {
        component["rules"] = json!([{
            "rule": rule, "scope": "both", "params": params, "message": "m",
        }]);
        component
    }

    /// The five, each with its parameter and the verdict an empty one reaches.
    const FIVE: [(&str, &str, &str); 5] = [
        ("matchesField", "target", "refuses every value"),
        ("notMatchesField", "target", "accepts every value"),
        ("regex", "pattern", "accepts every value"),
        ("oneOf", "values", "refuses every value"),
        ("notOneOf", "values", "accepts every value"),
    ];

    /// One detail for `params` on each of the five rules, checked for code,
    /// path and rule name. `sibling` is beside the rule's component, so a
    /// filled `target` would have something to name.
    fn refused_once(params_for: impl Fn(&str) -> Value, code: &str, says_verdict: bool) {
        for (rule, param, verdict) in FIVE {
            let component = with_rule(plain("amount"), rule, params_for(param));
            let details = definition_errors(&definition(vec![component, plain("sibling")]));

            assert_eq!(codes(&details), [code], "{rule}: {details:?}");
            assert_eq!(
                details[0].path,
                format!("definition.components.0.rules.0.params.{param}"),
                "{rule}"
            );
            assert_eq!(details[0].rule, rule);

            let message = &details[0].message;
            assert!(message.contains("`amount`"), "{rule}: {message}");
            assert!(message.contains(&format!("`{param}`")), "{rule}: {message}");

            if says_verdict {
                assert!(message.contains(verdict), "{rule}: {message}");
            }
        }
    }

    /// **AC1–AC3: an absent parameter.** `params` is there and an object, so
    /// the meta-schema is satisfied and nothing else would say a word.
    ///
    /// **Seen red, 2026-10-15**, with two mutations. Removing the
    /// `check_rule_params` call from `check_scope` reddens this and the seven
    /// tests below that expect a refusal — eight of the thirteen #722 tests;
    /// the five that expect silence stay green, as they should. Making the
    /// `RULE_TARGET_NOT_FOUND` guard `false` reddens only the three that
    /// expect that code — the sharper of the two, because it lands on the
    /// branch those tests name.
    #[test]
    fn a_missing_required_parameter_is_refused_once_on_each_rule() {
        refused_once(|_| json!({}), RULE_PARAM_MISSING, true);
    }

    /// **AC1–AC3: `""` and `[]`** — the shapes the builder seeds.
    #[test]
    fn an_empty_required_parameter_is_refused_once_on_each_rule() {
        refused_once(
            |param| match param {
                "values" => json!({ param: [] }),
                _ => json!({ param: "" }),
            },
            RULE_PARAM_MISSING,
            true,
        );
    }

    /// **AC1–AC3: the wrong JSON type.** A number where a string belongs, and
    /// a string where a list does — which submit would read as `"5"` and as no
    /// list at all.
    #[test]
    fn a_mistyped_required_parameter_is_refused_once_on_each_rule() {
        refused_once(
            |param| match param {
                "values" => json!({ param: "a,b" }),
                _ => json!({ param: 5 }),
            },
            RULE_PARAM_INVALID,
            false,
        );
    }

    /// **The second subject** ([coding standard] §2.9): every rule filled in
    /// stores, and a list's elements are not read (AC3).
    ///
    /// [coding standard]: ../../../../../docs/standards/01.%20Coding%20Standard.md
    #[test]
    fn a_filled_required_parameter_on_each_rule_stores() {
        let components = vec![
            with_rule(plain("a"), "matchesField", json!({"target": "b"})),
            with_rule(plain("b"), "notMatchesField", json!({"target": "a"})),
            with_rule(plain("c"), "regex", json!({"pattern": "^[0-9]+$"})),
            with_rule(plain("d"), "oneOf", json!({"values": [1, "two", null]})),
            with_rule(plain("e"), "notOneOf", json!({"values": [{}]})),
        ];

        let details = definition_errors(&definition(components));

        assert!(details.is_empty(), "{details:?}");
    }

    /// **AC2: an empty pattern is one defect, reported once.** It compiles, so
    /// the pattern checks have nothing of their own to say about it.
    ///
    /// **Retargeted by [#944] criterion 6**: its `flags: "u"` is now refused
    /// too, so beside the empty pattern it is a second detail at its own path,
    /// and the pattern is still not judged as a pattern.
    ///
    /// [#944]: https://github.com/sujanto-gaws/kelir/issues/944
    #[test]
    fn an_empty_pattern_is_reported_once_and_not_as_a_pattern_too() {
        let component = with_rule(plain("code"), "regex", json!({"pattern": "", "flags": "u"}));

        let details = definition_errors(&definition(vec![component]));

        assert_eq!(codes(&details), [RULE_PARAM_MISSING, RULE_PARAM_INVALID]);
        assert_eq!(
            details[0].path,
            "definition.components.0.rules.0.params.pattern"
        );
        assert_eq!(
            details[1].path,
            "definition.components.0.rules.0.params.flags"
        );
    }

    // -- A `regex` rule's `flags` ([#735]) and the keyword pattern ([#736]) --
    //
    // [#735]: https://github.com/sujanto-gaws/kelir/issues/735
    // [#736]: https://github.com/sujanto-gaws/kelir/issues/736

    /// **#735 AC8: each non-string `flags` is refused once, at its own path.**
    /// The pattern is one `check_patterns` would refuse under any string
    /// flags, so a pattern refusal beside the `flags` one would show the
    /// pattern judged under flags nobody can read (AC9).
    #[test]
    fn a_non_string_flags_is_refused_once_and_its_pattern_is_not_judged() {
        for flags in [
            json!(null),
            json!(true),
            json!(5),
            json!(["i"]),
            json!({"i": true}),
        ] {
            let component = with_rule(
                plain("code"),
                "regex",
                json!({"pattern": "^(a+)+$", "flags": flags}),
            );

            let details = definition_errors(&definition(vec![component]));

            assert_eq!(
                codes(&details),
                [RULE_PARAM_INVALID],
                "{flags}: {details:?}"
            );
            assert_eq!(
                details[0].path, "definition.components.0.rules.0.params.flags",
                "{flags}"
            );
            assert_eq!(details[0].rule, "regex");
            let message = &details[0].message;
            assert!(message.contains("`code`"), "{flags}: {message}");
            assert!(message.contains(json_kind(&flags)), "{flags}: {message}");
        }
    }

    /// **#735 AC9, the second subject**: an absent `flags` and `""` store,
    /// and a string `flags` is still read where it changes the verdict.
    #[test]
    fn an_absent_or_string_flags_stores_and_is_still_read() {
        for params in [
            json!({"pattern": "^[0-9]+$"}),
            json!({"pattern": "^[0-9]+$", "flags": ""}),
            json!({"pattern": "^[0-9]+$", "flags": "ims"}),
        ] {
            let component = with_rule(plain("code"), "regex", params.clone());
            let details = definition_errors(&definition(vec![component]));
            assert!(details.is_empty(), "{params}: {details:?}");
        }

        let backtracking = with_rule(
            plain("code"),
            "regex",
            json!({"pattern": "^(a+)+$", "flags": "i"}),
        );
        let details = definition_errors(&definition(vec![backtracking]));
        assert_eq!(codes(&details), [PATTERN_BACKTRACKING_SHAPE]);
        assert_eq!(
            details[0].path,
            "definition.components.0.rules.0.params.pattern"
        );
    }

    // -- A `regex` rule's string `flags` ([#944]) --
    //
    // [#944]: https://github.com/sujanto-gaws/kelir/issues/944

    /// **#944 criterion 1: `i`, `m` and `s`, each at most once, in any order,
    /// store**, as do an absent `flags` and `""`. The pattern is one the
    /// checks pass under every one of them.
    #[test]
    fn a_string_flags_of_i_m_and_s_each_once_stores() {
        for flags in ["", "i", "m", "s", "ms", "sim", "ims", "msi"] {
            let component = with_rule(
                plain("code"),
                "regex",
                json!({"pattern": "^[0-9]+$", "flags": flags}),
            );
            let details = definition_errors(&definition(vec![component]));
            assert!(details.is_empty(), "{flags:?}: {details:?}");
        }
    }

    /// **#944 criteria 2–6: any other character, and a repeated letter, is
    /// one `RULE_PARAM_INVALID` at `params.flags`**, whose message names the
    /// field, each offending character or repeated letter, and the remedy,
    /// and is not the non-string message. The pattern is one `check_patterns`
    /// would refuse under any flags that store, so a pattern refusal beside
    /// the `flags` one would show it judged under flags nobody reads alike.
    #[test]
    fn a_string_flags_outside_i_m_and_s_or_repeating_one_is_refused_once() {
        // (flags, each character the message must name)
        let cases: [(&str, &[&str]); 14] = [
            ("u", &["'u'"]),
            ("g", &["'g'"]),
            ("y", &["'y'"]),
            ("d", &["'d'"]),
            ("v", &["'v'"]),
            ("true", &["'t'", "'r'", "'u'", "'e'"]),
            ("I", &["'I'"]),
            (" ", &["' '"]),
            ("é", &["'é'"]),
            ("iu", &["'u'"]),
            ("ii", &["'i'"]),
            ("imm", &["'m'"]),
            ("sis", &["'s'"]),
            ("gii", &["'g'", "'i'"]),
        ];

        for (flags, named) in cases {
            let component = with_rule(
                plain("code"),
                "regex",
                json!({"pattern": "^(a+)+$", "flags": flags}),
            );

            let details = definition_errors(&definition(vec![component]));

            assert_eq!(
                codes(&details),
                [RULE_PARAM_INVALID],
                "{flags:?}: {details:?}"
            );
            assert_eq!(
                details[0].path, "definition.components.0.rules.0.params.flags",
                "{flags:?}"
            );
            assert_eq!(details[0].rule, "regex");
            let message = &details[0].message;
            assert!(message.contains("`code`"), "{flags:?}: {message}");
            for character in named {
                assert!(message.contains(character), "{flags:?}: {message}");
            }
            assert!(
                message
                    .contains("use only the letters i, m and s, each once, or leave `flags` out"),
                "{flags:?}: {message}"
            );
            assert!(
                !message.contains("rather than a string"),
                "{flags:?} is a string: {message}"
            );
        }
    }

    /// **#944 criterion 7: the refusal reads neither a rule's `scope` nor its
    /// place.** A `client`-scoped rule still runs in the browser, which
    /// throws on the letters; each detail names its own rule's index, behind
    /// a rule that is not a `regex`, at the top level, in a fieldset, a
    /// column, a tab and a data grid's row.
    #[test]
    fn a_refused_string_flags_is_refused_in_every_scope_and_place_at_its_own_index() {
        let flagged = |key: &str| {
            let mut component = plain(key);
            component["rules"] = json!([
                {"rule": "oneOf", "scope": "both", "params": {"values": [1]}, "message": "m"},
                {"rule": "regex", "scope": "client",
                 "params": {"pattern": "^[0-9]+$", "flags": "u"}, "message": "m"},
                {"rule": "regex", "scope": "both",
                 "params": {"pattern": "^[0-9]+$", "flags": "ii"}, "message": "m"},
                {"rule": "regex", "scope": "server",
                 "params": {"pattern": "^[0-9]+$", "flags": "g"}, "message": "m"},
            ]);
            component
        };

        let details = definition_errors(&definition(vec![
            flagged("top"),
            json!({"id": "panel", "role": "layout", "type": "fieldset",
                   "components": [flagged("in_panel")]}),
            json!({"id": "cols", "role": "layout", "type": "columns",
                   "columns": [{"components": [flagged("in_column")]}]}),
            json!({"id": "tabs", "role": "layout", "type": "tabs",
                   "tabs": [{"title": "One", "components": [flagged("in_tab")]}]}),
            datagrid("lines", vec![flagged("in_row")]),
        ]));

        let mut expected = Vec::new();
        for place in [
            "definition.components.0",
            "definition.components.1.components.0",
            "definition.components.2.columns.0.components.0",
            "definition.components.3.tabs.0.components.0",
            "definition.components.4.components.0",
        ] {
            for index in 1..=3 {
                expected.push(format!("{place}.rules.{index}.params.flags"));
            }
        }
        let mut found: Vec<String> = details
            .iter()
            .inspect(|detail| assert_eq!(detail.code, RULE_PARAM_INVALID, "{detail:?}"))
            .map(|detail| detail.path.clone())
            .collect();
        found.sort();
        expected.sort();
        assert_eq!(found, expected);
    }

    /// **#735: a missing pattern and a non-string `flags` are two defects**,
    /// each at its own path, and neither hides the other.
    #[test]
    fn a_missing_pattern_and_a_non_string_flags_are_both_reported() {
        let component = with_rule(plain("code"), "regex", json!({"flags": true}));

        let details = definition_errors(&definition(vec![component]));

        assert_eq!(codes(&details), [RULE_PARAM_MISSING, RULE_PARAM_INVALID]);
        assert_eq!(
            details[0].path,
            "definition.components.0.rules.0.params.pattern"
        );
        assert_eq!(
            details[1].path,
            "definition.components.0.rules.0.params.flags"
        );
    }

    /// **#736 AC10: an empty keyword pattern is refused once**, as
    /// `RULE_PARAM_MISSING` at the keyword's path, in every place a component
    /// can stand.
    #[test]
    fn an_empty_keyword_pattern_is_refused_once() {
        let mut empty = plain("code");
        empty["validation"]["pattern"] = json!("");
        let mut row = plain("line");
        row["validation"]["pattern"] = json!("");

        let details = definition_errors(&definition(vec![empty, datagrid("lines", vec![row])]));

        assert_eq!(codes(&details), [RULE_PARAM_MISSING, RULE_PARAM_MISSING]);
        assert_eq!(
            details[0].path,
            "definition.components.0.validation.pattern"
        );
        assert_eq!(
            details[1].path,
            "definition.components.1.components.0.validation.pattern"
        );
        assert_eq!(details[0].rule, "pattern");
        assert!(
            details[0].message.contains("accepts every value"),
            "{}",
            details[0].message
        );
    }

    /// **#736 AC10, the second subject**: no keyword, and a filled one, store;
    /// a filled one is still judged as before.
    #[test]
    fn a_missing_or_filled_keyword_pattern_is_judged_as_before() {
        let mut filled = plain("code");
        filled["validation"]["pattern"] = json!("^[0-9]+$");
        assert!(definition_errors(&definition(vec![plain("none"), filled])).is_empty());

        let mut backtracking = plain("code");
        backtracking["validation"]["pattern"] = json!("^(a+)+$");
        let details = definition_errors(&definition(vec![backtracking]));
        assert_eq!(codes(&details), [PATTERN_BACKTRACKING_SHAPE]);
    }

    fn datagrid(key: &str, rows: Vec<Value>) -> Value {
        json!({
            "id": key, "role": "data", "type": "datagrid", "key": key, "label": key,
            "validation": {"type": "array"}, "components": rows,
        })
    }

    /// **AC4, the row half.** At submit a row's rule reads the row, so a
    /// sibling column is found and a top-level field of any name is not — in
    /// every `scope` the rule can declare.
    #[test]
    fn a_row_rule_reads_its_row_and_not_the_top_level() {
        for scope in ["client", "server", "both"] {
            let mut sibling = with_rule(plain("confirm"), "matchesField", json!({"target": "qty"}));
            sibling["rules"][0]["scope"] = json!(scope);
            let mut outside =
                with_rule(plain("other"), "notMatchesField", json!({"target": "top"}));
            outside["rules"][0]["scope"] = json!(scope);

            let details = definition_errors(&definition(vec![
                plain("top"),
                datagrid("lines", vec![plain("qty"), sibling, outside]),
            ]));

            assert_eq!(codes(&details), [RULE_TARGET_NOT_FOUND], "{scope}");
            assert_eq!(
                details[0].path,
                "definition.components.1.components.2.rules.0.params.target"
            );
            assert!(
                details[0].message.contains("`top`"),
                "{}",
                details[0].message
            );
        }
    }

    /// **AC4, the reverse.** A top-level rule cannot see into a row: at submit
    /// the payload's `qty` is not there, only `lines`.
    #[test]
    fn a_top_level_rule_naming_a_row_field_is_refused() {
        let details = definition_errors(&definition(vec![
            with_rule(plain("total"), "matchesField", json!({"target": "qty"})),
            datagrid("lines", vec![plain("qty")]),
        ]));

        assert_eq!(codes(&details), [RULE_TARGET_NOT_FOUND]);
        assert_eq!(
            details[0].path,
            "definition.components.0.rules.0.params.target"
        );
    }

    /// **AC4: layouts are transparent**, on both ends — a rule inside a
    /// fieldset names a field inside a column, and both are top-level keys.
    #[test]
    fn a_target_inside_a_layout_is_in_the_same_scope() {
        let details = definition_errors(&definition(vec![
            json!({
                "id": "panel", "role": "layout", "type": "fieldset",
                "components": [with_rule(plain("confirm"), "matchesField", json!({"target": "email"}))]
            }),
            json!({
                "id": "cols", "role": "layout", "type": "columns",
                "columns": [{"components": [plain("email")]}]
            }),
        ]));

        assert!(details.is_empty(), "{details:?}");
    }

    /// **AC4: a data grid's own key is a top-level field**, whose value at
    /// submit is the array of rows.
    #[test]
    fn a_data_grids_own_key_is_a_target_at_the_top_level() {
        let details = definition_errors(&definition(vec![
            with_rule(plain("copy"), "notMatchesField", json!({"target": "lines"})),
            datagrid("lines", vec![plain("qty")]),
        ]));

        assert!(details.is_empty(), "{details:?}");
    }

    /// **AC5.** A rule comparing a value with itself — and the verdict is the
    /// reverse of an empty target's, which the message says.
    #[test]
    fn a_target_that_is_the_rules_own_key_is_refused() {
        for (rule, verdict) in [
            ("matchesField", "accepts every value"),
            ("notMatchesField", "refuses every value"),
        ] {
            let details = definition_errors(&definition(vec![with_rule(
                plain("email"),
                rule,
                json!({"target": "email"}),
            )]));

            assert_eq!(codes(&details), [RULE_PARAM_INVALID], "{rule}");
            assert_eq!(
                details[0].path,
                "definition.components.0.rules.0.params.target"
            );
            assert!(
                details[0].message.contains(verdict),
                "{}",
                details[0].message
            );
        }
    }

    /// **AC6 and AC7: nothing is said twice, and nothing outside the five.**
    #[test]
    fn what_another_check_owns_is_left_to_it() {
        let no_params = {
            let mut component = plain("a");
            component["rules"] = json!([{"rule": "oneOf", "scope": "both", "message": "m"}]);
            component
        };
        let components = vec![
            // The meta-schema's: `params` absent, and `params` not an object.
            no_params,
            with_rule(plain("b"), "matchesField", json!("target")),
            // The §3.2 and §3.3 rules take nothing this backend reads.
            with_rule(plain("c"), "passwordStrength", json!({})),
            with_rule(plain("d"), "unique", json!({})),
        ];

        assert!(definition_errors(&definition(components)).is_empty());

        // An unregistered name is `RULE_NOT_REGISTERED` and nothing more.
        let details = definition_errors(&definition(vec![with_rule(
            plain("e"),
            "matchesFeild",
            json!({}),
        )]));

        assert_eq!(codes(&details), [RULE_NOT_REGISTERED]);
    }

    /// **AC8: every problem at once**, beside a detail from another check.
    #[test]
    fn every_empty_rule_is_reported_in_one_answer() {
        let details = definition_errors(&definition(vec![
            with_rule(plain("a"), "oneOf", json!({"values": []})),
            with_rule(plain("b"), "matchesField", json!({"target": "nowhere"})),
            field("c", json!({"+": [{"var": "c"}, 1]})),
        ]));

        assert_eq!(
            codes(&details),
            [RULE_PARAM_MISSING, RULE_TARGET_NOT_FOUND, CALCULATION_CYCLE]
        );
    }

    /// The table names registry rules only. A misspelt entry would check
    /// nothing, silently, because no definition could carry the name.
    #[test]
    fn every_required_parameter_belongs_to_a_registered_rule() {
        for required in REQUIRED_PARAMS {
            assert!(is_registered(required.rule), "{}", required.rule);
        }

        let names: Vec<&str> = REQUIRED_PARAMS
            .iter()
            .map(|required| required.rule)
            .collect();
        let five: Vec<&str> = FIVE.iter().map(|(rule, _, _)| *rule).collect();
        assert_eq!(names, five);
    }
}
