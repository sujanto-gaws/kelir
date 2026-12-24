//! **The OpenAPI document keeps what the last release's promised**
//! ([API stability policy](../../docs/standards/07.%20API%20Stability%20Policy.md)
//! §2.2 and §6, FR-API-010).
//!
//! The policy's §6 held everything but the list of operations by review: *no
//! test compares one release's OpenAPI document with the previous release's.*
//! This one does. It needs no database: the document is `ApiDoc::openapi()`.
//!
//! # What is compared
//!
//! - **The baseline**: `tests/api_baseline/openapi.json`, the document as the
//!   last release shipped it. The release that cuts a version replaces it
//!   (Release Process §4), and [`the_baseline_is_the_last_releases`] fails
//!   until it does.
//! - **The current document**: what this tree would serve at
//!   `/api/docs/openapi.json`.
//!
//! Only the operations under `/api/v1` are compared, and the schemas they
//! reach: the operational routes at the root are outside the policy (its §1.4).
//!
//! # What fails
//!
//! The rows of the policy's §2.2 that a document can show, read from the
//! caller's side. **A request may not accept less, and a response may not
//! return more kinds of thing or fewer fields.**
//!
//! | §2.2's row | What this test reads |
//! |---|---|
//! | An operation removed, or its path or method changed | An operation of the baseline that the document lacks. Capture names are not compared. |
//! | A request or response field removed or renamed | A property, a parameter, a request body or a content type of the baseline that is gone |
//! | A field's type, format or nullability changed | A request that takes fewer types, a response that returns more; `format` and `const`; a response that may now be `null` or absent; a request that no longer takes `null`; a response union that gains an alternative, a request union that loses one |
//! | A required request field or parameter added, or an optional one made required | `required` of a request object, a parameter and a request body |
//! | A request refused that was accepted before | A bound added or tightened in a request, a `pattern` added or changed, an `enum` put where none was, `additionalProperties: false` put where it was not |
//! | A documented default or bound changed | `default` either way; a bound loosened or dropped in a response |
//! | A status code changed for the same outcome | A response status of the baseline that is gone |
//! | An enum value removed or renamed | A value of a baseline `enum` that is gone |
//! | A new permission required | Only this much: an operation that was public and now declares a security requirement, or whose requirement changed |
//!
//! # What passes
//!
//! Everything §2.1 allows that a document can show: a new operation, a new
//! optional request field or parameter, a new response field, a new enum
//! value, a new response status, a bound loosened in a request. So does what
//! follows from the two rules above: a request that takes more types or
//! another alternative, a response that returns fewer, a union reordered, and
//! an `enum` dropped, which in a response is §2.1's new value returned. And
//! every change of prose: `description`, `summary`, `tags`, `operationId`,
//! examples and the names of the schemas, which are not on the wire.
//!
//! # What it cannot see
//!
//! **A document that does not change says nothing about behaviour.** A rule
//! enforced in a handler and not written in a schema, an `error.code`, a
//! `details[].rule`, the permission an operation checks, and a status sent for
//! an outcome the document does not list are §2.2's as much as the rows above,
//! and stay with review (the policy's §6).
//!
//! **Some of the document is not read either**: `propertyNames`, a parameter's
//! `style` and `explode`, a response's headers, parameters written on a
//! path and not on its operation, `components.securitySchemes` (how a caller
//! signs in), and a parameter, response or request body written as a `$ref`.
//! Nor are `prefixItems`, `not`, `discriminator`, `writeOnly`,
//! `contentEncoding`, properties written beside a `oneOf`, or an enum written
//! as a `oneOf` of single values. Kelir's document has none of these today
//! but `securitySchemes`. **The parts of the one upload are not read**:
//! `POST /documents/{id}/attachments` documents its multipart body as a
//! string, and its parts in prose.
//!
//! **A response is read one way.** One that narrows, returning fewer types,
//! never `null` where it could, or inside a new bound, passes: a client that
//! read the old answers reads the new. The policy's §2.2 rows on type,
//! nullability and bounds name no direction, and §6 says this test reads
//! them so.
//!
//! **One accepted line can cover more than one difference.** After a type
//! changes or a field goes, nothing further is read at that place, and a
//! finding in a named schema is reported once for every operation that
//! reaches it. Read the whole change before accepting a line.
//!
//! **It can cry wolf** at a document written another way with the same
//! meaning: `enum: ["A"]` for `const: "A"`, a type list for the same
//! `oneOf`, a content type gaining `; charset=utf-8`. Those are accepted as
//! *the document changed and the wire did not*. `integer` and `number` are two types here, so one widened to the
//! other is found in a request as well.
//!
//! # An intended break
//!
//! `tests/api_baseline/accepted-breaks.txt` lists a finding word for word,
//! under a comment that says why the policy allows it: it closes a
//! vulnerability (§5), it is a specification's tightening whose window has
//! ended (§4.2), it removes `/api/v1` itself after its window (§4.1), or
//! the document changed and the wire did not. An entry that no longer matches a finding fails, so the file
//! empties itself when the baseline is replaced.
//!
//! # Replacing the baseline
//!
//! `KELIR_WRITE_API_BASELINE=1 cargo test --test api_is_stable` writes the
//! current document to the baseline file. It is run on the release commit and
//! at no other time: run anywhere else, it erases what the test compares with.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde_json::{json, Map, Value};
use utoipa::OpenApi;

use kelir_backend::router::ApiDoc;

const BASELINE: &str = "tests/api_baseline/openapi.json";
const ACCEPTED: &str = "tests/api_baseline/accepted-breaks.txt";
const WRITE: &str = "KELIR_WRITE_API_BASELINE";

/// The methods a path item can carry.
const METHODS: [&str; 8] = [
    "get", "post", "put", "patch", "delete", "head", "options", "trace",
];

/// Bounds a value must be at or above, and at or below.
const LOWER: [&str; 5] = [
    "minimum",
    "exclusiveMinimum",
    "minLength",
    "minItems",
    "minProperties",
];
const UPPER: [&str; 5] = [
    "maximum",
    "exclusiveMaximum",
    "maxLength",
    "maxItems",
    "maxProperties",
];

/// Which way a value travels. A schema used both ways is read both ways.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Direction {
    Request,
    Response,
}

impl Direction {
    fn word(self) -> &'static str {
        match self {
            Direction::Request => "request",
            Direction::Response => "response",
        }
    }
}

fn file(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn current_document() -> Value {
    serde_json::to_value(ApiDoc::openapi()).expect("the document serialises")
}

/// The document with only the paths the policy covers (its §1.3 and §1.4).
fn covered(mut document: Value) -> Value {
    if let Some(paths) = document["paths"].as_object_mut() {
        paths.retain(|template, _| template.starts_with("/api/v1/"));
    }
    document
}

/// A schema with its `$ref` followed and its `allOf` folded into one object,
/// and the name it had in `components.schemas` if it had one. A keyword
/// written beside a `$ref` stands over the schema the reference names.
fn resolved(document: &Value, schema: &Value) -> (Value, Option<String>) {
    let mut schema = schema.clone();
    let mut name = None;
    for _ in 0..32 {
        let Some(reference) = schema
            .get("$ref")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
        else {
            break;
        };
        let key = reference
            .strip_prefix("#/components/schemas/")
            .unwrap_or_else(|| panic!("a reference this test cannot follow: {reference}"));
        let mut target = document["components"]["schemas"]
            .get(key)
            .unwrap_or_else(|| panic!("the document refers to a schema it lacks: {key}"))
            .clone();
        if let (Some(target), Some(beside)) = (target.as_object_mut(), schema.as_object()) {
            for (keyword, value) in beside {
                if keyword != "$ref" {
                    target.insert(keyword.clone(), value.clone());
                }
            }
        }
        // With a keyword of its own beside it, the place is not the named
        // schema any more, and is read where it stands.
        let prose = [
            "$ref",
            "description",
            "summary",
            "title",
            "example",
            "examples",
        ];
        let own = schema.as_object().is_some_and(|beside| {
            beside
                .keys()
                .any(|keyword| !prose.contains(&keyword.as_str()))
        });
        name = if own { None } else { Some(key.to_owned()) };
        schema = target;
    }
    if let Some(parts) = schema.get("allOf").and_then(Value::as_array).cloned() {
        let mut folded = schema.as_object().cloned().unwrap_or_default();
        folded.remove("allOf");
        for part in &parts {
            let (part, _) = resolved(document, part);
            for (key, value) in part.as_object().into_iter().flatten() {
                match key.as_str() {
                    "properties" => {
                        let properties = folded
                            .entry("properties")
                            .or_insert_with(|| json!({}))
                            .as_object_mut()
                            .expect("properties is an object");
                        for (property, schema) in value.as_object().into_iter().flatten() {
                            properties.insert(property.clone(), schema.clone());
                        }
                    }
                    "required" => {
                        let required = folded
                            .entry("required")
                            .or_insert_with(|| json!([]))
                            .as_array_mut()
                            .expect("required is an array");
                        for field in value.as_array().into_iter().flatten() {
                            if !required.contains(field) {
                                required.push(field.clone());
                            }
                        }
                    }
                    _ => {
                        folded.entry(key.clone()).or_insert_with(|| value.clone());
                    }
                }
            }
        }
        schema = Value::Object(folded);
    }
    (schema, name)
}

/// What a schema allows, with `null` taken out of it and counted apart.
struct Shape {
    nullable: bool,
    /// The alternatives that are not `null`: one, unless the schema is a union.
    alternatives: Vec<Value>,
    name: Option<String>,
}

fn types_of(schema: &Value) -> BTreeSet<String> {
    match schema.get("type") {
        Some(Value::String(one)) => BTreeSet::from([one.clone()]),
        Some(Value::Array(many)) => many
            .iter()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect(),
        _ => BTreeSet::new(),
    }
}

fn is_only_null(schema: &Value) -> bool {
    types_of(schema) == BTreeSet::from(["null".to_owned()])
}

fn shape(document: &Value, schema: &Value) -> Shape {
    let (schema, name) = resolved(document, schema);
    let union = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))
        .and_then(Value::as_array);
    if let Some(variants) = union {
        let nullable = variants.iter().any(is_only_null);
        let rest: Vec<&Value> = variants
            .iter()
            .filter(|variant| !is_only_null(variant))
            .collect();
        if let [one] = rest[..] {
            let inner = shape(document, one);
            return Shape {
                nullable: nullable || inner.nullable,
                alternatives: inner.alternatives,
                name: inner.name.or(name),
            };
        }
        return Shape {
            nullable,
            alternatives: rest.into_iter().cloned().collect(),
            name,
        };
    }
    let nullable = types_of(&schema).contains("null");
    Shape {
        nullable,
        alternatives: vec![schema],
        name,
    }
}

struct Comparison<'a> {
    old: &'a Value,
    new: &'a Value,
    findings: BTreeSet<String>,
    /// Named schemas already read in a direction, so each is read once and a
    /// schema that contains itself ends.
    seen: BTreeSet<(String, String, Direction)>,
}

impl<'a> Comparison<'a> {
    fn run(old: &'a Value, new: &'a Value) -> BTreeSet<String> {
        let mut comparison = Comparison {
            old,
            new,
            findings: BTreeSet::new(),
            seen: BTreeSet::new(),
        };
        comparison.operations();
        comparison.findings
    }

    fn find(&mut self, place: &str, what: impl AsRef<str>) {
        self.findings.insert(format!("{place}: {}", what.as_ref()));
    }

    /// A finding about a value, which says which way the value travels.
    fn find_in(&mut self, place: &str, direction: Direction, what: impl AsRef<str>) {
        self.findings
            .insert(format!("{place} ({}): {}", direction.word(), what.as_ref()));
    }

    fn operations(&mut self) {
        let empty = Map::new();
        let new_paths: BTreeMap<String, (&String, &Value)> = self.new["paths"]
            .as_object()
            .unwrap_or(&empty)
            .iter()
            .map(|(template, item)| (without_capture_names(template), (template, item)))
            .collect();
        let old_paths = self.old["paths"].as_object().cloned().unwrap_or_default();
        for (template, old_item) in &old_paths {
            let new_side = new_paths.get(&without_capture_names(template)).copied();
            for method in METHODS {
                let Some(old_operation) = old_item.get(method) else {
                    continue;
                };
                let place = format!("{} {template}", method.to_uppercase());
                let new_operation = new_side.and_then(|(_, item)| item.get(method));
                let (Some((new_template, _)), Some(new_operation)) = (new_side, new_operation)
                else {
                    self.find(&place, "the operation is gone");
                    continue;
                };
                self.operation(&place, template, old_operation, new_template, new_operation);
            }
        }
    }

    fn operation(
        &mut self,
        place: &str,
        old_template: &str,
        old: &Value,
        new_template: &str,
        new: &Value,
    ) {
        self.parameters(place, old_template, old, new_template, new);
        self.request_body(place, &old["requestBody"], &new["requestBody"]);
        self.responses(place, &old["responses"], &new["responses"]);

        // A caller who met one of the old requirements must still meet one.
        let (old_security, new_security) = (requirements(old), requirements(new));
        let still_enough = old_security
            .iter()
            .all(|had| new_security.iter().any(|needs| needs.is_subset(had)));
        if !still_enough {
            if old_security.contains(&BTreeSet::new()) {
                self.find(
                    place,
                    "it was public and now declares a security requirement",
                );
            } else {
                self.find(place, "its security requirement changed");
            }
        }
    }

    fn parameters(
        &mut self,
        place: &str,
        old_template: &str,
        old: &Value,
        new_template: &str,
        new: &Value,
    ) {
        let (old_captures, new_captures) = (captures(old_template), captures(new_template));
        let key = |parameter: &Value, captures: &[String]| -> (String, String) {
            let location = parameter["in"].as_str().unwrap_or_default().to_owned();
            let name = parameter["name"].as_str().unwrap_or_default().to_owned();
            match location.as_str() {
                // A capture is known by its position: its name is not sent.
                "path" => {
                    let position = captures.iter().position(|capture| *capture == name);
                    let name = position.map_or(name, |index| format!("#{index}"));
                    (location, name)
                }
                // A header's name is read whatever its case.
                "header" => (location, name.to_ascii_lowercase()),
                _ => (location, name),
            }
        };
        let list = |operation: &Value| -> Vec<Value> {
            operation["parameters"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        };
        let new_parameters: BTreeMap<(String, String), Value> = list(new)
            .into_iter()
            .map(|parameter| (key(&parameter, &new_captures), parameter))
            .collect();
        let mut known = BTreeSet::new();
        for old_parameter in list(old) {
            let key = key(&old_parameter, &old_captures);
            let name = old_parameter["name"].as_str().unwrap_or_default();
            let location = &key.0;
            let here = format!("{place}, {location} parameter `{name}`");
            known.insert(key.clone());
            let Some(new_parameter) = new_parameters.get(&key) else {
                self.find(&here, "the parameter is gone");
                continue;
            };
            if !is_true(&old_parameter["required"]) && is_true(&new_parameter["required"]) {
                self.find(&here, "it was optional and is now required");
            }
            self.schema(
                &here,
                &old_parameter["schema"],
                &new_parameter["schema"],
                Direction::Request,
            );
        }
        for (key, new_parameter) in &new_parameters {
            if !known.contains(key) && key.0 != "path" && is_true(&new_parameter["required"]) {
                let name = new_parameter["name"].as_str().unwrap_or_default();
                self.find(
                    &format!("{place}, {} parameter `{name}`", key.0),
                    "a new parameter is required",
                );
            }
        }
    }

    fn request_body(&mut self, place: &str, old: &Value, new: &Value) {
        let here = format!("{place}, request body");
        match (old.is_null(), new.is_null()) {
            (true, true) => {}
            (true, false) => {
                if is_true(&new["required"]) {
                    self.find(&here, "a request body is now required");
                }
            }
            (false, true) => self.find(&here, "the request body is gone"),
            (false, false) => {
                if !is_true(&old["required"]) && is_true(&new["required"]) {
                    self.find(&here, "it was optional and is now required");
                }
                self.content(&here, &old["content"], &new["content"], Direction::Request);
            }
        }
    }

    fn responses(&mut self, place: &str, old: &Value, new: &Value) {
        for (status, old_response) in old.as_object().into_iter().flatten() {
            let here = format!("{place}, response {status}");
            let Some(new_response) = new.get(status) else {
                self.find(&here, "the status is gone");
                continue;
            };
            self.content(
                &here,
                &old_response["content"],
                &new_response["content"],
                Direction::Response,
            );
        }
    }

    fn content(&mut self, place: &str, old: &Value, new: &Value, direction: Direction) {
        for (media, old_media) in old.as_object().into_iter().flatten() {
            let here = if media == "application/json" {
                place.to_owned()
            } else {
                format!("{place}, `{media}`")
            };
            let Some(new_media) = new.get(media) else {
                self.find(place, format!("`{media}` is gone"));
                continue;
            };
            match (old_media.get("schema"), new_media.get("schema")) {
                (Some(old_schema), Some(new_schema)) => {
                    self.schema(&here, old_schema, new_schema, direction);
                }
                (Some(_), None) => self.find(&here, "its schema is gone"),
                (None, _) => {}
            }
        }
    }

    /// `place` never carries the direction: [`Self::find_in`] adds it.
    fn schema(&mut self, place: &str, old: &Value, new: &Value, direction: Direction) {
        let (old_shape, new_shape) = (shape(self.old, old), shape(self.new, new));

        // Whether `null` is allowed belongs to the place that uses the schema.
        match direction {
            Direction::Response if !old_shape.nullable && new_shape.nullable => {
                self.find_in(place, direction, "it was never null and may now be null");
            }
            Direction::Request if old_shape.nullable && !new_shape.nullable => {
                self.find_in(place, direction, "it took null and no longer does");
            }
            _ => {}
        }

        // What a named schema holds is reported once, under its name: both
        // names when the place now refers to another schema.
        let mut inner = place.to_owned();
        if let (Some(old_name), Some(new_name)) = (&old_shape.name, &new_shape.name) {
            if !self
                .seen
                .insert((old_name.clone(), new_name.clone(), direction))
            {
                return;
            }
            inner = if old_name == new_name {
                format!("schema `{old_name}`")
            } else {
                format!("schema `{old_name}` (now `{new_name}`)")
            };
        }

        if let ([old_body], [new_body]) = (&old_shape.alternatives[..], &new_shape.alternatives[..])
        {
            self.body(&inner, old_body, new_body, direction);
        } else {
            self.union(
                &inner,
                &old_shape.alternatives,
                &new_shape.alternatives,
                direction,
            );
        }
    }

    /// A union, whose alternatives are matched whatever their order. A
    /// request may gain an alternative and a response may lose one.
    fn union(&mut self, place: &str, old: &[Value], new: &[Value], direction: Direction) {
        let mut free: Vec<usize> = (0..new.len()).collect();
        let mut changed = Vec::new();
        for (index, old_alternative) in old.iter().enumerate() {
            let twin = free
                .iter()
                .position(|&candidate| self.agrees(old_alternative, &new[candidate], direction));
            match twin {
                Some(position) => {
                    free.remove(position);
                }
                None => changed.push(index),
            }
        }
        // What found no twin is read against what is left, in order.
        let mut left = free.into_iter();
        for index in changed {
            let here = format!("{place}, alternative {}", index + 1);
            match left.next() {
                Some(candidate) => self.schema(&here, &old[index], &new[candidate], direction),
                None if direction == Direction::Request => {
                    self.find_in(&here, direction, "the alternative is gone");
                }
                None => {}
            }
        }
        if left.next().is_some() && direction == Direction::Response {
            self.find_in(
                place,
                direction,
                format!(
                    "it was one of {} shape(s) and may now be one of {}",
                    old.len(),
                    new.len()
                ),
            );
        }
    }

    /// Whether reading `old` against `new` finds nothing.
    fn agrees(&self, old: &Value, new: &Value, direction: Direction) -> bool {
        let mut trial = Comparison {
            old: self.old,
            new: self.new,
            findings: BTreeSet::new(),
            seen: BTreeSet::new(),
        };
        trial.schema("", old, new, direction);
        trial.findings.is_empty()
    }

    fn body(&mut self, place: &str, old: &Value, new: &Value, direction: Direction) {
        let without_null = |schema: &Value| -> BTreeSet<String> {
            let mut types = types_of(schema);
            types.remove("null");
            types
        };
        // No stated type is any type. A request may come to take more types
        // and a response to return fewer.
        let (old_types, new_types) = (without_null(old), without_null(new));
        let kept = match direction {
            Direction::Request => {
                new_types.is_empty() || (!old_types.is_empty() && new_types.is_superset(&old_types))
            }
            Direction::Response => {
                old_types.is_empty() || (!new_types.is_empty() && new_types.is_subset(&old_types))
            }
        };
        if !kept {
            self.find_in(
                place,
                direction,
                format!(
                    "its type was {} and is now {}",
                    listed(&old_types),
                    listed(&new_types)
                ),
            );
            return;
        }
        for keyword in ["format", "default", "const"] {
            if old.get(keyword) != new.get(keyword) {
                self.find_in(
                    place,
                    direction,
                    format!(
                        "its {keyword} was {} and is now {}",
                        shown(old.get(keyword)),
                        shown(new.get(keyword))
                    ),
                );
            }
        }

        // `null` in an enum is nullability, which the place has answered.
        match (
            old.get("enum").and_then(Value::as_array),
            new.get("enum").and_then(Value::as_array),
        ) {
            (Some(old_values), Some(new_values)) => {
                for value in old_values {
                    if !value.is_null() && !new_values.contains(value) {
                        self.find_in(place, direction, format!("the enum value {value} is gone"));
                    }
                }
            }
            (None, Some(_)) if direction == Direction::Request => {
                self.find_in(place, direction, "it is now limited to an enum");
            }
            _ => {}
        }

        for (bounds, is_lower) in [(LOWER, true), (UPPER, false)] {
            for bound in bounds {
                let was = old.get(bound).and_then(Value::as_f64);
                let is = new.get(bound).and_then(Value::as_f64);
                if was == is {
                    continue;
                }
                // Tighter: a floor raised or a ceiling lowered, or one put
                // where there was none.
                let tighter = match (was, is) {
                    (_, None) => false,
                    (None, Some(_)) => true,
                    (Some(was), Some(is)) => (is > was) == is_lower,
                };
                let breaking = match direction {
                    Direction::Request => tighter,
                    Direction::Response => !tighter,
                };
                if breaking {
                    self.find_in(
                        place,
                        direction,
                        format!(
                            "`{bound}` was {} and is now {}",
                            shown(old.get(bound)),
                            shown(new.get(bound))
                        ),
                    );
                }
            }
        }
        for rule in ["pattern", "multipleOf", "uniqueItems"] {
            let (was, is) = (old.get(rule), new.get(rule));
            let breaking = match direction {
                Direction::Request => is.is_some() && was != is,
                Direction::Response => was.is_some() && was != is,
            };
            if breaking {
                self.find_in(
                    place,
                    direction,
                    format!("`{rule}` was {} and is now {}", shown(was), shown(is)),
                );
            }
        }

        let empty = Map::new();
        let old_properties = old["properties"].as_object().unwrap_or(&empty);
        let new_properties = new["properties"].as_object().unwrap_or(&empty);
        let (old_required, new_required) = (required(old), required(new));
        for (field, old_schema) in old_properties {
            let Some(new_schema) = new_properties.get(field) else {
                self.find_in(place, direction, format!("the field `{field}` is gone"));
                continue;
            };
            match direction {
                Direction::Request
                    if !old_required.contains(field) && new_required.contains(field) =>
                {
                    self.find_in(
                        place,
                        direction,
                        format!("the field `{field}` was optional and is now required"),
                    );
                }
                Direction::Response
                    if old_required.contains(field) && !new_required.contains(field) =>
                {
                    self.find_in(
                        place,
                        direction,
                        format!("the field `{field}` was always there and may now be absent"),
                    );
                }
                _ => {}
            }
            self.schema(
                &format!("{place}.{field}"),
                old_schema,
                new_schema,
                direction,
            );
        }
        if direction == Direction::Request {
            for field in new_properties.keys() {
                if !old_properties.contains_key(field) && new_required.contains(field) {
                    self.find_in(
                        place,
                        direction,
                        format!("a new field `{field}` is required"),
                    );
                }
            }
        }

        // The fields a map takes beside its named ones, and an array's items.
        // Where neither is stated, any value is taken: `{}`.
        let (old_others, new_others) = (
            old.get("additionalProperties"),
            new.get("additionalProperties"),
        );
        let closed = |others: Option<&Value>| others == Some(&Value::Bool(false));
        if direction == Direction::Request && !closed(old_others) && closed(new_others) {
            self.find_in(place, direction, "it took other fields and no longer does");
        }
        let any = json!({});
        let stated = |others: Option<&Value>| matches!(others, Some(Value::Object(_)));
        if (stated(old_others) || stated(new_others)) && !closed(old_others) && !closed(new_others)
        {
            let old_others = old_others
                .filter(|others| others.is_object())
                .unwrap_or(&any);
            let new_others = new_others
                .filter(|others| others.is_object())
                .unwrap_or(&any);
            self.schema(&format!("{place}.*"), old_others, new_others, direction);
        }
        if old.get("items").is_some() || new.get("items").is_some() {
            self.schema(
                &format!("{place}[]"),
                old.get("items").unwrap_or(&any),
                new.get("items").unwrap_or(&any),
                direction,
            );
        }
    }
}

fn is_true(value: &Value) -> bool {
    value.as_bool() == Some(true)
}

fn required(schema: &Value) -> BTreeSet<String> {
    schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(ToOwned::to_owned)
        .collect()
}

fn listed(types: &BTreeSet<String>) -> String {
    if types.is_empty() {
        return "unstated".to_owned();
    }
    types.iter().cloned().collect::<Vec<_>>().join(" or ")
}

fn shown(value: Option<&Value>) -> String {
    value.map_or_else(|| "unstated".to_owned(), Value::to_string)
}

/// The ways an operation may be called: each a set of scheme names, with
/// `scheme:scope` for each scope asked. The empty set is a call with no
/// credential, which is the only way when `security` is absent, `[]` or `[{}]`.
fn requirements(operation: &Value) -> BTreeSet<BTreeSet<String>> {
    let all: BTreeSet<BTreeSet<String>> = operation["security"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|requirement| {
            let mut needs = BTreeSet::new();
            for (scheme, scopes) in requirement.as_object().into_iter().flatten() {
                needs.insert(scheme.clone());
                for scope in scopes.as_array().into_iter().flatten() {
                    needs.insert(format!("{scheme}:{}", scope.as_str().unwrap_or_default()));
                }
            }
            needs
        })
        .collect();
    if all.is_empty() {
        return BTreeSet::from([BTreeSet::new()]);
    }
    all
}

fn captures(template: &str) -> Vec<String> {
    template
        .split('{')
        .skip(1)
        .filter_map(|rest| rest.split('}').next())
        .map(ToOwned::to_owned)
        .collect()
}

/// `/forms/{id}` and `/forms/{formId}` are one path on the wire.
fn without_capture_names(template: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for character in template.chars() {
        match character {
            '{' => {
                inside = true;
                out.push_str("{}");
            }
            '}' => inside = false,
            _ if !inside => out.push(character),
            _ => {}
        }
    }
    out
}

/// The accepted findings, and the entries that stand under no reason. A
/// reason is a comment in the entry's own block; the file's first block is
/// its heading, and is nobody's reason.
fn accepted(text: &str) -> (BTreeSet<String>, Vec<String>) {
    let mut entries = BTreeSet::new();
    let mut unreasoned = Vec::new();
    let (mut heading, mut reasoned) = (true, false);
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            heading = false;
            reasoned = false;
        } else if let Some(comment) = line.strip_prefix('#') {
            reasoned = reasoned || (!heading && !comment.trim().is_empty());
        } else {
            if !reasoned {
                unreasoned.push(line.to_owned());
            }
            entries.insert(line.to_owned());
        }
    }
    (entries, unreasoned)
}

/// What the findings and the accepted file make of each other.
struct Verdict {
    /// Found and not accepted: the break the test refuses.
    unexpected: Vec<String>,
    /// Accepted and no longer found: a line that would silence a later break
    /// of the same words.
    stale: Vec<String>,
    /// Accepted under no reason of its own.
    unreasoned: Vec<String>,
}

fn verdict(findings: &BTreeSet<String>, accepted_text: &str) -> Verdict {
    let (accepted, unreasoned) = accepted(accepted_text);

    Verdict {
        unexpected: findings.difference(&accepted).cloned().collect(),
        stale: accepted.difference(findings).cloned().collect(),
        unreasoned,
    }
}

/// Whether the baseline is to be rewritten: [`WRITE`] is exactly `1`, and
/// this is not CI. Any other value is refused aloud, since `=0` or an empty
/// value is somebody who did not mean it; and CI never rewrites what it is
/// there to hold.
fn rewriting(write: Option<&str>, ci: bool) -> Result<bool, String> {
    match write {
        None => Ok(false),
        Some("1") if !ci => Ok(true),
        Some("1") => Err(format!(
            "{WRITE} is set in CI, which never rewrites {BASELINE}"
        )),
        Some(other) => Err(format!(
            "{WRITE} is `{other}`; only `1` rewrites {BASELINE}"
        )),
    }
}

/// The baseline. With [`WRITE`] set it is first written from the current
/// document, once, whichever test asks first.
fn baseline() -> Value {
    static WRITTEN: std::sync::Once = std::sync::Once::new();
    let path = file(BASELINE);
    let write = std::env::var(WRITE).ok();
    let rewrite = rewriting(write.as_deref(), std::env::var_os("CI").is_some())
        .unwrap_or_else(|refusal| panic!("{refusal}"));
    if rewrite {
        WRITTEN.call_once(|| {
            let mut text =
                serde_json::to_string_pretty(&current_document()).expect("the document serialises");
            text.push('\n');
            std::fs::write(&path, text)
                .unwrap_or_else(|error| panic!("{BASELINE} cannot be written: {error}"));
        });
    }
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{BASELINE} cannot be read: {error}"));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{BASELINE} is not JSON: {error}"))
}

fn operation_count(document: &Value) -> usize {
    document["paths"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(_, item)| {
            METHODS
                .iter()
                .filter(|method| !item[**method].is_null())
                .count()
        })
        .sum()
}

#[test]
fn the_api_keeps_what_the_last_release_promised() {
    let (old, new) = (covered(baseline()), covered(current_document()));
    assert!(
        operation_count(&old) >= 100 && operation_count(&new) >= 100,
        "the baseline has {} operations and the document {}, so one of them is not the API",
        operation_count(&old),
        operation_count(&new)
    );

    let findings = Comparison::run(&old, &new);
    let text = std::fs::read_to_string(file(ACCEPTED))
        .unwrap_or_else(|error| panic!("{ACCEPTED} cannot be read: {error}"));
    let Verdict {
        unexpected,
        stale,
        unreasoned,
    } = verdict(&findings, &text);

    assert!(
        unexpected.is_empty(),
        "\n{} breaking change(s) to /api/v1 against the last release's document \
         (API stability policy §2.2):\n\n{}\n\n\
         A breaking change ships as /api/v2 and leaves /api/v1 as it was (§4.1), unless it \
         closes a vulnerability (§5). If the policy allows this one, or the document \
         changed and the wire did not, \
         add the line above, word for word, to {ACCEPTED} under a comment that says why. \
         Do not rewrite {BASELINE}: it is replaced on a release commit only.\n",
        unexpected.len(),
        unexpected
            .iter()
            .map(|finding| format!("  {finding}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );

    assert!(
        stale.is_empty(),
        "\n{ACCEPTED} accepts what is no longer found. Remove:\n\n{}\n",
        stale
            .iter()
            .map(|entry| format!("  {entry}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    assert!(
        unreasoned.is_empty(),
        "\n{ACCEPTED} accepts these with no comment above them saying why:\n\n{}\n",
        unreasoned.join("\n"),
    );
}

/// The baseline is replaced when a release is cut, and not left a release
/// behind: its `info.version` is the newest version `CHANGELOG.md` has a
/// section for.
#[test]
fn the_baseline_is_the_last_releases() {
    let changelog = std::fs::read_to_string(file("../CHANGELOG.md")).expect("CHANGELOG.md reads");
    let released = changelog
        .lines()
        .filter_map(|line| line.strip_prefix("## ["))
        .filter_map(|rest| rest.split(']').next())
        .find(|version| {
            // `1.2.0`, and not `Unreleased` or a pre-release.
            !version.is_empty() && version.chars().all(|c| c.is_ascii_digit() || c == '.')
        })
        .expect("CHANGELOG.md has a released section");
    let baseline = baseline();
    assert_eq!(
        baseline["info"]["version"].as_str(),
        Some(released),
        "{BASELINE} is the document of another release than CHANGELOG.md's newest, {released}. \
         The release commit replaces it: {WRITE}=1 cargo test --test api_is_stable"
    );
}

/// A document small enough to read, with one of everything the comparison
/// reads: a parameter, a request body, a response, a named schema used both
/// ways, a nullable reference, an enum, a bound and a map.
fn small() -> Value {
    json!({
        "paths": {
            "/forms/{id}": {
                "put": {
                    "parameters": [
                        { "name": "id", "in": "path", "required": true,
                          "schema": { "type": "string", "format": "uuid" } },
                        { "name": "dryRun", "in": "query", "required": false,
                          "schema": { "type": "boolean" } },
                        { "name": "pageSize", "in": "query", "required": false,
                          "schema": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 } }
                    ],
                    "requestBody": {
                        "required": true,
                        "content": { "application/json": { "schema": { "$ref": "#/components/schemas/FormInput" } } }
                    },
                    "responses": {
                        "200": { "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Form" } } } },
                        "404": { "description": "No such form" }
                    },
                    "security": [ { "bearer": [] } ]
                }
            },
            "/health": { "get": { "responses": { "200": { "description": "Up" } } } }
        },
        "components": { "schemas": {
            "FormInput": {
                "type": "object",
                "required": ["title"],
                "properties": {
                    "title": { "type": "string", "maxLength": 200 },
                    "note": { "type": ["string", "null"] },
                    "status": { "$ref": "#/components/schemas/Status" },
                    "labels": { "type": "object", "additionalProperties": { "type": "string" } }
                }
            },
            "Form": {
                "type": "object",
                "required": ["id", "title", "status"],
                "properties": {
                    "id": { "type": "string", "format": "uuid" },
                    "title": { "type": "string" },
                    "status": { "$ref": "#/components/schemas/Status" },
                    "owner": { "oneOf": [ { "type": "null" }, { "$ref": "#/components/schemas/Owner" } ] },
                    "tags": { "type": "array", "maxItems": 10, "items": { "type": "string" } }
                }
            },
            "Owner": { "type": "object", "required": ["name"], "properties": { "name": { "type": "string" } } },
            "Status": { "type": "string", "enum": ["DRAFT", "PUBLISHED"] }
        } }
    })
}

/// `small()` with the value at a JSON pointer replaced, or removed for `None`.
fn changed(pointer: &str, value: Option<Value>) -> Value {
    let mut document = small();
    let (parent, key) = pointer.rsplit_once('/').expect("a pointer with a parent");
    let parent = document
        .pointer_mut(parent)
        .unwrap_or_else(|| panic!("small() has nothing at {parent}"));
    let key = key.replace("~1", "/");
    match (parent, value) {
        (Value::Object(map), Some(value)) => {
            map.insert(key, value);
        }
        (Value::Object(map), None) => {
            assert!(
                map.remove(&key).is_some(),
                "small() has nothing at {pointer}"
            );
        }
        (Value::Array(list), Some(value)) => list.push(value),
        (Value::Array(list), None) => {
            list.remove(key.parse().expect("an index"));
        }
        _ => panic!("{pointer} is not in an object or an array"),
    }
    document
}

const PUT: &str = "/paths/~1forms~1{id}/put";
const INPUT: &str = "/components/schemas/FormInput";
const FORM: &str = "/components/schemas/Form";

/// **Each row of the module's table refuses what it says**, and names it once.
#[test]
fn a_breaking_change_is_found() {
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "an operation removed",
            changed("/paths/~1health", None),
            "GET /health: the operation is gone",
        ),
        (
            "a query parameter removed",
            changed(&format!("{PUT}/parameters/1"), None),
            "PUT /forms/{id}, query parameter `dryRun`: the parameter is gone",
        ),
        (
            "an optional parameter made required",
            changed(&format!("{PUT}/parameters/1/required"), Some(json!(true))),
            "PUT /forms/{id}, query parameter `dryRun`: it was optional and is now required",
        ),
        (
            "a required parameter added",
            changed(
                &format!("{PUT}/parameters/-"),
                Some(json!({ "name": "tenant", "in": "query", "required": true, "schema": { "type": "string" } })),
            ),
            "PUT /forms/{id}, query parameter `tenant`: a new parameter is required",
        ),
        (
            "a parameter's ceiling lowered",
            changed(&format!("{PUT}/parameters/2/schema/maximum"), Some(json!(50))),
            "PUT /forms/{id}, query parameter `pageSize` (request): `maximum` was 100 and is now 50",
        ),
        (
            "a parameter's floor raised",
            changed(&format!("{PUT}/parameters/2/schema/minimum"), Some(json!(5))),
            "PUT /forms/{id}, query parameter `pageSize` (request): `minimum` was 1 and is now 5",
        ),
        (
            "a documented default changed",
            changed(&format!("{PUT}/parameters/2/schema/default"), Some(json!(50))),
            "PUT /forms/{id}, query parameter `pageSize` (request): its default was 20 and is now 50",
        ),
        (
            "a request body removed",
            changed(&format!("{PUT}/requestBody"), None),
            "PUT /forms/{id}, request body: the request body is gone",
        ),
        (
            "a response status removed",
            changed(&format!("{PUT}/responses/404"), None),
            "PUT /forms/{id}, response 404: the status is gone",
        ),
        (
            "a response's content type removed",
            changed(&format!("{PUT}/responses/200/content"), Some(json!({}))),
            "PUT /forms/{id}, response 200: `application/json` is gone",
        ),
        (
            "a public operation closed",
            changed("/paths/~1health/get/security", Some(json!([{ "bearer": [] }]))),
            "GET /health: it was public and now declares a security requirement",
        ),
        (
            "a security requirement changed",
            changed(&format!("{PUT}/security"), Some(json!([{ "apiKey": [] }]))),
            "PUT /forms/{id}: its security requirement changed",
        ),
        (
            "a request field removed",
            changed(&format!("{INPUT}/properties/note"), None),
            "schema `FormInput` (request): the field `note` is gone",
        ),
        (
            "a response field removed",
            changed(&format!("{FORM}/properties/tags"), None),
            "schema `Form` (response): the field `tags` is gone",
        ),
        (
            "an optional request field made required",
            changed(&format!("{INPUT}/required"), Some(json!(["title", "note"]))),
            "schema `FormInput` (request): the field `note` was optional and is now required",
        ),
        (
            "a required request field added",
            {
                let mut document =
                    changed(&format!("{INPUT}/properties/code"), Some(json!({ "type": "string" })));
                document["components"]["schemas"]["FormInput"]["required"] = json!(["title", "code"]);
                document
            },
            "schema `FormInput` (request): a new field `code` is required",
        ),
        (
            "a response field that may now be absent",
            changed(&format!("{FORM}/required"), Some(json!(["id", "title"]))),
            "schema `Form` (response): the field `status` was always there and may now be absent",
        ),
        (
            "a response field that may now be null",
            changed(&format!("{FORM}/properties/title/type"), Some(json!(["string", "null"]))),
            "schema `Form`.title (response): it was never null and may now be null",
        ),
        (
            "a request field that no longer takes null",
            changed(&format!("{INPUT}/properties/note/type"), Some(json!("string"))),
            "schema `FormInput`.note (request): it took null and no longer does",
        ),
        (
            "a type changed",
            changed(&format!("{FORM}/properties/title/type"), Some(json!("integer"))),
            "schema `Form`.title (response): its type was string and is now integer",
        ),
        (
            "a format changed",
            changed(&format!("{FORM}/properties/id/format"), None),
            "schema `Form`.id (response): its format was \"uuid\" and is now unstated",
        ),
        (
            "a request bound tightened",
            changed(&format!("{INPUT}/properties/title/maxLength"), Some(json!(100))),
            "schema `FormInput`.title (request): `maxLength` was 200 and is now 100",
        ),
        (
            "a request bound added",
            changed(&format!("{INPUT}/properties/title/minLength"), Some(json!(1))),
            "schema `FormInput`.title (request): `minLength` was unstated and is now 1",
        ),
        (
            "a request pattern added",
            changed(&format!("{INPUT}/properties/title/pattern"), Some(json!("^[A-Z]"))),
            "schema `FormInput`.title (request): `pattern` was unstated and is now \"^[A-Z]\"",
        ),
        (
            "a response bound loosened",
            changed(&format!("{FORM}/properties/tags/maxItems"), Some(json!(20))),
            "schema `Form`.tags (response): `maxItems` was 10 and is now 20",
        ),
        (
            "a request closed to other fields",
            changed(&format!("{INPUT}/additionalProperties"), Some(json!(false))),
            "schema `FormInput` (request): it took other fields and no longer does",
        ),
        (
            "a map's value type changed",
            changed(
                &format!("{INPUT}/properties/labels/additionalProperties/type"),
                Some(json!("integer")),
            ),
            "schema `FormInput`.labels.* (request): its type was string and is now integer",
        ),
        (
            "an array's item type changed",
            changed(&format!("{FORM}/properties/tags/items/type"), Some(json!("integer"))),
            "schema `Form`.tags[] (response): its type was string and is now integer",
        ),
        (
            "a field behind a nullable reference removed",
            changed("/components/schemas/Owner/properties/name", None),
            "schema `Owner` (response): the field `name` is gone",
        ),
        (
            "a request field limited to an enum",
            changed(&format!("{INPUT}/properties/title/enum"), Some(json!(["A", "B"]))),
            "schema `FormInput`.title (request): it is now limited to an enum",
        ),
    ];
    for (name, new, expected) in cases {
        let findings = Comparison::run(&small(), &new);
        assert_eq!(
            findings.iter().map(String::as_str).collect::<Vec<_>>(),
            vec![expected],
            "{name}"
        );
    }
}

/// An enum used both ways is found both ways, once each.
#[test]
fn an_enum_value_removed_is_found_in_each_direction() {
    let new = changed("/components/schemas/Status/enum", Some(json!(["DRAFT"])));
    let findings = Comparison::run(&small(), &new);
    assert_eq!(
        findings.into_iter().collect::<Vec<_>>(),
        vec![
            "schema `Status` (request): the enum value \"PUBLISHED\" is gone",
            "schema `Status` (response): the enum value \"PUBLISHED\" is gone",
        ]
    );
}

/// **What §2.1 allows passes**, and so does every change of prose.
#[test]
fn an_allowed_change_is_not_found() {
    let cases: Vec<(&str, Value)> = vec![
        ("nothing", small()),
        (
            "a new operation",
            changed(
                "/paths/~1forms",
                Some(json!({ "get": { "responses": { "200": {} } } })),
            ),
        ),
        (
            "a new method on a path",
            changed(
                "/paths/~1health/head",
                Some(json!({ "responses": { "200": {} } })),
            ),
        ),
        ("a capture renamed", {
            let mut document = small();
            let item = document["paths"]
                .as_object_mut()
                .expect("paths")
                .remove("/forms/{id}")
                .expect("the path");
            document["paths"]["/forms/{formId}"] = item;
            document["paths"]["/forms/{formId}"]["put"]["parameters"][0]["name"] = json!("formId");
            document
        }),
        (
            "a new optional parameter",
            changed(
                &format!("{PUT}/parameters/-"),
                Some(
                    json!({ "name": "q", "in": "query", "required": false, "schema": { "type": "string" } }),
                ),
            ),
        ),
        (
            "a new optional request field",
            changed(
                &format!("{INPUT}/properties/code"),
                Some(json!({ "type": "string" })),
            ),
        ),
        ("a new response field, required or not", {
            let mut document = changed(
                &format!("{FORM}/properties/code"),
                Some(json!({ "type": "string" })),
            );
            document["components"]["schemas"]["Form"]["required"] =
                json!(["id", "title", "status", "code"]);
            document
        }),
        (
            "a new enum value",
            changed(
                "/components/schemas/Status/enum",
                Some(json!(["DRAFT", "PUBLISHED", "ARCHIVED"])),
            ),
        ),
        (
            "a new response status",
            changed(
                &format!("{PUT}/responses/422"),
                Some(json!({ "description": "Refused" })),
            ),
        ),
        (
            "a request bound loosened",
            changed(
                &format!("{INPUT}/properties/title/maxLength"),
                Some(json!(500)),
            ),
        ),
        (
            "a request bound dropped",
            changed(&format!("{INPUT}/properties/title/maxLength"), None),
        ),
        (
            "a response bound tightened",
            changed(&format!("{FORM}/properties/tags/maxItems"), Some(json!(5))),
        ),
        (
            "a required request field made optional",
            changed(&format!("{INPUT}/required"), Some(json!([]))),
        ),
        (
            "a request field that now takes null",
            changed(
                &format!("{INPUT}/properties/title/type"),
                Some(json!(["string", "null"])),
            ),
        ),
        (
            "a response field that is no longer null",
            changed(
                &format!("{FORM}/properties/owner"),
                Some(json!({ "$ref": "#/components/schemas/Owner" })),
            ),
        ),
        (
            "a protected operation opened",
            changed(&format!("{PUT}/security"), None),
        ),
        (
            "a description",
            changed(&format!("{FORM}/description"), Some(json!("A form."))),
        ),
        ("a schema renamed", {
            let text = small().to_string().replace("FormInput", "FormWrite");
            serde_json::from_str(&text).expect("still JSON")
        }),
        (
            "a schema inlined",
            changed(
                &format!("{FORM}/properties/status"),
                Some(json!({ "type": "string", "enum": ["DRAFT", "PUBLISHED"] })),
            ),
        ),
    ];
    for (name, new) in cases {
        let findings = Comparison::run(&small(), &new);
        assert!(findings.is_empty(), "{name}: {findings:?}");
    }
}

/// `small()` twice, each with a field `v` of the given schema on both `Form`
/// (a response) and `FormInput` (a request).
fn with_field(old: Value, new: Value) -> (Value, Value) {
    let put = |schema: Value| {
        let mut document = small();
        for name in ["Form", "FormInput"] {
            document["components"]["schemas"][name]["properties"]["v"] = schema.clone();
        }
        document
    };
    (put(old), put(new))
}

/// **A change is judged by the way the value travels**: a request may take
/// more and a response may return less. Unions are matched whatever their
/// order, and a map or an array with nothing stated takes any value.
#[test]
fn a_change_is_judged_by_its_direction() {
    let string = || json!({ "type": "string" });
    let integer = || json!({ "type": "integer" });
    let cases: Vec<(&str, (Value, Value), Vec<&str>)> = vec![
        (
            "a map's values opened",
            with_field(
                json!({ "type": "object", "additionalProperties": string() }),
                json!({ "type": "object" }),
            ),
            vec!["schema `Form`.v.* (response): its type was string and is now unstated"],
        ),
        (
            "a map's values limited",
            with_field(
                json!({ "type": "object", "additionalProperties": true }),
                json!({ "type": "object", "additionalProperties": string() }),
            ),
            vec!["schema `FormInput`.v.* (request): its type was unstated and is now string"],
        ),
        (
            "an array's items opened",
            with_field(
                json!({ "type": "array", "items": string() }),
                json!({ "type": "array" }),
            ),
            vec!["schema `Form`.v[] (response): its type was string and is now unstated"],
        ),
        (
            "a union that gains an alternative",
            with_field(
                json!({ "oneOf": [string(), integer()] }),
                json!({ "oneOf": [string(), integer(), { "type": "boolean" }] }),
            ),
            vec!["schema `Form`.v (response): it was one of 2 shape(s) and may now be one of 3"],
        ),
        (
            "a union that loses an alternative",
            with_field(
                json!({ "oneOf": [string(), integer(), { "type": "boolean" }] }),
                json!({ "oneOf": [string(), integer()] }),
            ),
            vec!["schema `FormInput`.v, alternative 3 (request): the alternative is gone"],
        ),
        (
            "a union reordered",
            with_field(
                json!({ "oneOf": [string(), integer()] }),
                json!({ "oneOf": [integer(), string()] }),
            ),
            vec![],
        ),
        (
            "a union's alternative changed",
            with_field(
                json!({ "oneOf": [string(), integer()] }),
                json!({ "oneOf": [string(), { "type": "number" }] }),
            ),
            vec![
                "schema `FormInput`.v, alternative 2 (request): its type was integer and is now number",
                "schema `Form`.v, alternative 2 (response): its type was integer and is now number",
            ],
        ),
        (
            "a type widened",
            with_field(integer(), json!({ "type": ["integer", "string"] })),
            vec!["schema `Form`.v (response): its type was integer and is now integer or string"],
        ),
        (
            "a type narrowed",
            with_field(json!({ "type": ["integer", "string"] }), integer()),
            vec!["schema `FormInput`.v (request): its type was integer or string and is now integer"],
        ),
        (
            "null taken out of a type and its enum",
            with_field(
                json!({ "type": ["string", "null"], "enum": ["A", null] }),
                json!({ "type": "string", "enum": ["A"] }),
            ),
            vec!["schema `FormInput`.v (request): it took null and no longer does"],
        ),
        (
            "an enum dropped",
            with_field(json!({ "type": "string", "enum": ["A"] }), string()),
            vec![],
        ),
        (
            "a keyword beside a reference",
            with_field(
                json!({ "$ref": "#/components/schemas/Status", "default": "DRAFT" }),
                json!({ "$ref": "#/components/schemas/Status", "default": "PUBLISHED" }),
            ),
            vec![
                "schema `FormInput`.v (request): its default was \"DRAFT\" and is now \"PUBLISHED\"",
                "schema `Form`.v (response): its default was \"DRAFT\" and is now \"PUBLISHED\"",
            ],
        ),
        (
            "a field of a folded allOf",
            with_field(
                json!({ "allOf": [
                    { "$ref": "#/components/schemas/Owner" },
                    { "type": "object", "properties": { "extra": { "type": "string" } } }
                ] }),
                json!({ "allOf": [ { "$ref": "#/components/schemas/Owner" }, { "type": "object" } ] }),
            ),
            vec![
                "schema `FormInput`.v (request): the field `extra` is gone",
                "schema `Form`.v (response): the field `extra` is gone",
            ],
        ),
        (
            "a place that now refers to another schema",
            {
                let (old, mut new) = with_field(
                    json!({ "$ref": "#/components/schemas/Owner" }),
                    json!({ "$ref": "#/components/schemas/Owner2" }),
                );
                new["components"]["schemas"]["Owner2"] = json!({ "type": "object" });
                new["components"]["schemas"]["FormInput"]["properties"]["v"] =
                    json!({ "$ref": "#/components/schemas/Owner" });
                (old, new)
            },
            vec!["schema `Owner` (now `Owner2`) (response): the field `name` is gone"],
        ),
        (
            "a request body made required",
            (
                changed(&format!("{PUT}/requestBody/required"), Some(json!(false))),
                small(),
            ),
            vec!["PUT /forms/{id}, request body: it was optional and is now required"],
        ),
        (
            "a required request body added",
            (changed(&format!("{PUT}/requestBody"), None), small()),
            vec!["PUT /forms/{id}, request body: a request body is now required"],
        ),
        (
            "a request content type removed",
            (
                small(),
                changed(&format!("{PUT}/requestBody/content"), Some(json!({}))),
            ),
            vec!["PUT /forms/{id}, request body: `application/json` is gone"],
        ),
        (
            "a reference made nullable",
            (
                changed(
                    &format!("{FORM}/properties/owner"),
                    Some(json!({ "$ref": "#/components/schemas/Owner" })),
                ),
                small(),
            ),
            vec!["schema `Form`.owner (response): it was never null and may now be null"],
        ),
        (
            "a pattern changed",
            (
                changed(&format!("{INPUT}/properties/title/pattern"), Some(json!("^a"))),
                changed(&format!("{INPUT}/properties/title/pattern"), Some(json!("^b"))),
            ),
            vec!["schema `FormInput`.title (request): `pattern` was \"^a\" and is now \"^b\""],
        ),
        (
            "a default added",
            (
                small(),
                changed(&format!("{PUT}/parameters/1/schema/default"), Some(json!(true))),
            ),
            vec!["PUT /forms/{id}, query parameter `dryRun` (request): its default was unstated and is now true"],
        ),
        (
            "a response bound dropped",
            (small(), changed(&format!("{FORM}/properties/tags/maxItems"), None)),
            vec!["schema `Form`.tags (response): `maxItems` was 10 and is now unstated"],
        ),
        (
            "a scope asked",
            (
                small(),
                changed(&format!("{PUT}/security"), Some(json!([{ "bearer": ["admin"] }]))),
            ),
            vec!["PUT /forms/{id}: its security requirement changed"],
        ),
        (
            "another way to sign in",
            (
                small(),
                changed(
                    &format!("{PUT}/security"),
                    Some(json!([{ "bearer": [] }, { "apiKey": [] }])),
                ),
            ),
            vec![],
        ),
        (
            "an operation public by `[{}]` closed",
            (
                changed("/paths/~1health/get/security", Some(json!([{}]))),
                changed("/paths/~1health/get/security", Some(json!([{ "bearer": [] }]))),
            ),
            vec!["GET /health: it was public and now declares a security requirement"],
        ),
    ];
    for (name, (old, new), expected) in cases {
        let findings = Comparison::run(&old, &new);
        assert_eq!(
            findings.iter().map(String::as_str).collect::<Vec<_>>(),
            expected,
            "{name}"
        );
    }
}

/// An accepted finding stands under a reason of its own: the file's heading
/// is not one, and neither is a comment in another block.
#[test]
fn an_accepted_break_needs_its_own_reason() {
    let text = "# The heading.\nunder the heading\n\n# Why: #1.\nreasoned\nalso reasoned\n\nbare\n\n#\nunder an empty comment\n";
    let (entries, unreasoned) = accepted(text);
    assert_eq!(entries.len(), 5);
    assert_eq!(
        unreasoned,
        vec!["under the heading", "bare", "under an empty comment"]
    );
}

/// **An accepted line that is no longer found fails**, which is what empties
/// the file when the baseline is replaced, and what keeps an old line from
/// silencing a later break of the same words.
#[test]
fn an_accepted_break_that_is_no_longer_found_is_stale() {
    let findings: BTreeSet<String> = ["found and accepted", "found alone"]
        .map(str::to_owned)
        .into();
    let text = "# The heading.\n\n# Why: #1.\nfound and accepted\nfound no longer\n";
    let Verdict {
        unexpected,
        stale,
        unreasoned,
    } = verdict(&findings, text);

    assert_eq!(unexpected, vec!["found alone"]);
    assert_eq!(stale, vec!["found no longer"]);
    assert!(unreasoned.is_empty());
}

/// Only `1`, and never in CI.
#[test]
fn the_baseline_is_rewritten_only_on_purpose() {
    assert_eq!(rewriting(None, false), Ok(false));
    assert_eq!(rewriting(None, true), Ok(false));
    assert_eq!(rewriting(Some("1"), false), Ok(true));
    for (write, ci) in [("1", true), ("0", false), ("", false), ("true", false)] {
        assert!(rewriting(Some(write), ci).is_err(), "`{write}`, CI {ci}");
    }
}

/// **Every keyword the comparison names is read.** Each is put on a request
/// field that had none, which is a request refused that was accepted before.
/// **The keywords are written out here**, not taken from the lists above: a
/// test that walked those lists would follow a keyword dropped from them, or
/// misspelt in them, and stay green.
#[test]
fn each_bound_and_rule_is_read() {
    let title = format!("{INPUT}/properties/title");
    // `maxLength` is left out: `small()`'s title already carries one.
    let floors = [
        "minimum",
        "exclusiveMinimum",
        "minLength",
        "minItems",
        "minProperties",
    ];
    let ceilings = ["maximum", "exclusiveMaximum", "maxItems", "maxProperties"];
    let keywords =
        floors
            .iter()
            .chain(&ceilings)
            .copied()
            .chain(["multipleOf", "uniqueItems", "pattern"]);

    // **Each bound is read the right way up.** On a request a floor raised
    // or a ceiling lowered refuses what was taken, and the other move does
    // not; a bound filed under the wrong list would read both backwards.
    for (bounds, is_floor) in [(&floors[..], true), (&ceilings[..], false)] {
        for bound in bounds {
            let at = |value: i64| changed(&format!("{title}/{bound}"), Some(json!(value)));
            let (raised, lowered) = (
                Comparison::run(&at(1), &at(2)),
                Comparison::run(&at(2), &at(1)),
            );
            let (tighter, looser) = if is_floor {
                (raised, lowered)
            } else {
                (lowered, raised)
            };
            assert_eq!(tighter.len(), 1, "{bound} tightened: {tighter:?}");
            assert!(looser.is_empty(), "{bound} loosened: {looser:?}");
        }
    }

    for keyword in keywords {
        let value = match keyword {
            "uniqueItems" => json!(true),
            "pattern" => json!("^a"),
            _ => json!(1),
        };
        let findings = Comparison::run(
            &small(),
            &changed(&format!("{title}/{keyword}"), Some(value)),
        );

        assert_eq!(findings.len(), 1, "{keyword}: {findings:?}");
        assert!(
            findings
                .iter()
                .all(|finding| finding.contains(&format!("`{keyword}`"))),
            "{keyword}: {findings:?}"
        );
    }

    // `const` put on a request field, and a header parameter that differs
    // from the baseline's only by the case of its name, which is no change.
    let fixed = Comparison::run(
        &small(),
        &changed(&format!("{title}/const"), Some(json!("a"))),
    );
    assert_eq!(fixed.len(), 1, "{fixed:?}");

    let header = |name: &str| {
        changed(
            &format!("{PUT}/parameters/-"),
            Some(
                json!({ "name": name, "in": "header", "required": true, "schema": { "type": "string" } }),
            ),
        )
    };
    assert!(
        Comparison::run(&header("X-Request-Id"), &header("x-request-id")).is_empty(),
        "a header's name is compared without its case"
    );
}

/// Only `/api/v1` is compared.
#[test]
fn the_routes_at_the_root_are_left_out() {
    let document =
        covered(json!({ "paths": { "/health": {}, "/api/v1/forms": {}, "/api/v10/x": {} } }));
    assert_eq!(
        document["paths"]
            .as_object()
            .expect("paths")
            .keys()
            .collect::<Vec<_>>(),
        vec!["/api/v1/forms"]
    );
}

/// The comparison reads the real document to its leaves: an operation taken
/// out of it is found, and so is a field of a schema it returns, and nothing
/// else is.
#[test]
fn the_real_document_is_read() {
    let old = current_document();
    assert!(Comparison::run(&old, &old).is_empty());

    let mut new = old.clone();
    new["paths"]["/api/v1/auth/me"]
        .as_object_mut()
        .expect("GET /auth/me is documented")
        .remove("get")
        .expect("GET /auth/me is documented");
    assert_eq!(
        Comparison::run(&old, &new).into_iter().collect::<Vec<_>>(),
        vec!["GET /api/v1/auth/me: the operation is gone"]
    );

    let mut new = old.clone();
    new["components"]["schemas"]["CurrentUser"]["properties"]
        .as_object_mut()
        .expect("CurrentUser has properties")
        .remove("permissions")
        .expect("CurrentUser has permissions");
    assert_eq!(
        Comparison::run(&old, &new).into_iter().collect::<Vec<_>>(),
        vec!["schema `CurrentUser` (response): the field `permissions` is gone"]
    );
}
