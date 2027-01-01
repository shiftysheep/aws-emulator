// SPDX-License-Identifier: CC0-1.0

//! The member path a boundary refusal NAMES: the model's own traversal from an operation's
//! input to the offending member.
//!
//! THE RULE: the path a refusal states is that traversal spelled out — one segment per
//! structure AND per union member name, and a collection step for each element the
//! traversal passed through — so every segment of it is a member the request's shape
//! really has, and a client can map the path back onto its own payload.
//!
//! WHY THIS MODULE EXISTS: the two layers that build a path do not build it alike. The
//! validating walk descends into a value it already read and names every member it
//! passes, union members included. An ABSENT required member, though, is found while the
//! request is being READ, and the path is assembled as that failure travels back out, each
//! enclosing member prepending itself — and a union prepends nothing, because the read of
//! a union's one variant is not entered through a member of its own
//! (`vendor/smithy-macros`, read-only from here). A required member absent under a union
//! variant is therefore reported at a path that descends from a union straight into what
//! the variant targets: a path the request's shape does not have.
//!
//! What this module does about it is READ the reported path back against the model: every
//! segment of it is matched against the shape graph from an operation's input inwards, and
//! a union crossed without a segment of its own contributes the variant that makes the
//! REST of the path resolve. A path that already resolves is returned unchanged, and so is
//! one that the model reads more than one way — the model is what decides, never the
//! request. A path that crosses no union is therefore never rewritten: it is always a
//! reading of itself.
//!
//! Nothing here is keyed to a service, an operation, a member or a submitted value: the
//! rule is stated against whichever model a caller builds [`ModelledPaths`] from, so it
//! holds for every refusal of every operation of it, at whatever depth and through whatever
//! shapes the traversal ran. It lives here rather than in one service crate because every
//! service whose model nests a `@required` member under a union states the same rule.
//!
//! The traversal is also what a refusal has to read a MEMBER's own declaration off — the
//! `@range` bounds a clause states as the model declares them, for one — so the same reading
//! answers [`ModelledPaths::declared_trait`]: the trait node the model declares at the member
//! a reported path names, on the member itself or on the shape it targets. One traversal, one
//! parse of the shape map, and one rule about an ambiguous path for both answers.

use aws_smithy_schema_server::constraints::path;
use serde_json::{Map, Value};
use smithy_server_runtime::ViolationKind;

/// How many union variants one reading may cross without a segment of its own. A path
/// crosses one per union between the input and the offending member; the budget only stops
/// a self-referential union from being descended forever.
const MAX_VARIANTS_CROSSED: usize = 8;

/// How many readings of one path are collected before it is left alone. A path the model
/// reads two ways is already ambiguous, so nothing past the second decides anything.
const MAX_READINGS: usize = 4;

/// The trait a member the model REQUIRES declares, which is what tells the reading of an
/// absent member's path apart from the readings of a member that may be left out
/// ([`ModelledPaths::modelled_required`]).
const REQUIRED_TRAIT: &str = "smithy.api#required";

/// The `@length` trait as the model spells it, whose `min`/`max` bound a value's length
/// ([`ModelledPaths::declared_constraints`]).
const LENGTH_TRAIT: &str = "smithy.api#length";

/// The `@range` trait as the model spells it, whose `min`/`max` bound a numeric value.
const RANGE_TRAIT: &str = "smithy.api#range";

/// The `@pattern` trait as the model spells it, whose value is the expression a value has to
/// match.
const PATTERN_TRAIT: &str = "smithy.api#pattern";

/// The trait one MEMBER of an enumerated shape carries its admissible value on
/// ([`ModelledPaths::declared_enum_values`]).
const ENUM_VALUE_TRAIT: &str = "smithy.api#enumValue";

/// One bound of a `@length` trait node as the model writes it: a whole number of characters,
/// elements or bytes.
fn declared_bound(declared: &Value, bound: &str) -> Option<i64> {
    declared.get(bound)?.as_i64()
}

/// One bound of a `@range` trait node, as a requirement displays it: an integral bound
/// without a trailing `.0`, a fractional one with its decimals — the rendering the
/// framework's own clause carries, so a bound read off the model and one read off a
/// violation agree.
fn declared_number(declared: &Value, bound: &str) -> Option<String> {
    let number = declared.get(bound)?.as_f64()?;
    if number.fract() == 0.0 && number.is_finite() {
        return Some(format!("{number:.0}"));
    }
    Some(format!("{number}"))
}

/// One reading of a reported member path: the traversal the model admits for it, and the
/// MEMBER NODE that traversal ends at (`None` only for a reading that ends where it started,
/// which no reported path does).
#[derive(Debug)]
struct Reading<'graph> {
    /// The path as the model traverses it, which is what [`ModelledPaths::modelled`] answers.
    path: String,
    /// The member the path ends at, as the model declares it — the node a member's own
    /// traits are read off.
    member: Option<&'graph Value>,
}

/// One Smithy model's shape graph, as the paths of its operations' inputs are read against
/// it.
///
/// Built once per service from the model text (a compile-time constant, so the answer
/// cannot change while the process runs) and asked per refusal.
#[derive(Debug, Clone, Default)]
pub struct ModelledPaths {
    /// Every shape of the model, by shape id.
    shapes: Map<String, Value>,
    /// The shapes this model's operations read a request INTO — where every member path of
    /// a refusal starts. Which operation was called is not known at every refusal seam, so a
    /// path is read against all of them and only a reading they AGREE on is used.
    inputs: Vec<String>,
}

impl ModelledPaths {
    /// The shape graph `model_json` declares.
    ///
    /// A model that cannot be read leaves every path alone, which keeps the framework's own
    /// spelling — the fail-safe direction, since that spelling is what a refusal states
    /// without this seam at all.
    #[must_use]
    pub fn from_model(model_json: &str) -> Self {
        let model: Value = serde_json::from_str(model_json).unwrap_or(Value::Null);
        let Some(shapes) = model.get("shapes").and_then(Value::as_object) else {
            return Self::default();
        };
        let mut inputs: Vec<String> = shapes
            .values()
            .filter(|shape| shape.get("type").and_then(Value::as_str) == Some("operation"))
            .filter_map(|operation| target_of(operation.get("input")))
            .map(str::to_string)
            .collect();
        inputs.sort();
        inputs.dedup();
        Self {
            shapes: shapes.clone(),
            inputs,
        }
    }

    /// `reported` as the model traverses it: the one reading of it the shape graph admits,
    /// or `reported` itself when the graph admits none or several.
    #[must_use]
    pub fn modelled(&self, reported: &str) -> String {
        // One reading per distinct traversal, so a single entry IS the one reading the graph
        // admits.
        match self.readings(reported).as_slice() {
            [only] => only.path.clone(),
            _ => reported.to_string(),
        }
    }

    /// `reported` as the model traverses it to a member it REQUIRES: the reading whose
    /// terminal member declares `@required` where exactly one does, and [`Self::modelled`]
    /// otherwise.
    ///
    /// What a refusal about an ABSENT member states is a traversal to a member the model
    /// requires — a member the request may leave out is never reported missing — so where the
    /// graph reads one reported path several ways, the requirement itself says which reading it
    /// was: a union variant whose target REQUIRES the member the path ends at is the variant the
    /// read descended through, and one that merely declares a member of that name is not. Keyed
    /// to nothing but the model: no submitted value is consulted, and a path with one reading,
    /// or none whose member is required, is answered exactly as [`Self::modelled`] answers it.
    #[must_use]
    pub fn modelled_required(&self, reported: &str) -> String {
        let readings = self.readings(reported);
        let mut required = readings.iter().filter(|reading| {
            reading
                .member
                .and_then(|member| self.at(member, REQUIRED_TRAIT))
                .is_some()
        });
        match (required.next(), required.next()) {
            // One reading ends at a member the model requires: that is the traversal the
            // absence was found on.
            (Some(only), None) => only.path.clone(),
            _ => self.modelled(reported),
        }
    }

    /// The trait `trait_id` names, as the model declares it at the member `reported` names:
    /// the one on that member, else the one on the shape it targets.
    ///
    /// `None` when the graph places no such member, places several whose declarations
    /// disagree, or places one that declares the trait nowhere — the same rule
    /// [`Self::modelled`] follows, so a path the model reads two ways decides nothing here
    /// either.
    #[must_use]
    pub fn declared_trait(&self, reported: &str, trait_id: &str) -> Option<&Value> {
        self.agreed(&self.readings(reported), trait_id)
    }

    /// The shape id the member `reported` names TARGETS, under the same rule
    /// [`Self::declared_trait`] follows: `None` for a path the graph does not place, and for
    /// one it places two ways that target different shapes.
    ///
    /// What a refusal needs it for is reference data about a SHAPE rather than about a member
    /// — an expression a service publishes for a shape whose `@pattern` its model snapshot
    /// does not carry, which holds for every member targeting that shape, at any depth and in
    /// any operation.
    #[must_use]
    pub fn declared_target(&self, reported: &str) -> Option<&str> {
        let mut targeted = self
            .readings(reported)
            .into_iter()
            .map(|reading| reading.member.and_then(|member| target_of(Some(member))));
        let first = targeted.next()?;
        if targeted.any(|other| other != first) {
            return None;
        }
        first
    }

    /// The constraints the model declares at the member `reported` names, in the order a
    /// constraint clause states them: the `@length` maximum, its minimum, the `@range` bounds
    /// the same way, then the `@pattern`.
    ///
    /// The model-read counterpart of
    /// [`crate::validation_message::element_constraint_set`], whose reading is off a service's
    /// operation input SCHEMAS and so answers for a collection bound as a top-level member of
    /// an input and not for one nested inside structures: this one answers at whatever depth
    /// the path reaches, because it walks the shape graph. THE ORDER and the defaulting are
    /// that function's — a `@length` with no declared minimum bounds the value at `0`, the
    /// smallest length a Smithy `@length` can state — so a set read either way states the same
    /// requirements in the same order.
    ///
    /// Each trait is read through [`Self::declared_trait`], so a path the graph reads two ways
    /// contributes only what those readings AGREE on. A `@pattern` comes back as the MODEL
    /// writes it, which leaves the rendering of the expression to the caller exactly as that
    /// function leaves it. An enumerated target's value SET is not here: Smithy 2.0 declares
    /// those values as the target shape's own members rather than as a trait on it, and a
    /// refusal about one already carries the set the service held the value to.
    #[must_use]
    pub fn declared_constraints(&self, reported: &str) -> Vec<ViolationKind> {
        let mut declared: Vec<ViolationKind> = Vec::new();
        if let Some(length) = self.declared_trait(reported, LENGTH_TRAIT) {
            if let Some(max) = declared_bound(length, "max") {
                declared.push(ViolationKind::MaxLength(max));
            }
            declared.push(ViolationKind::MinLength(
                declared_bound(length, "min").unwrap_or(0),
            ));
        }
        if let Some(range) = self.declared_trait(reported, RANGE_TRAIT) {
            if let Some(max) = declared_number(range, "max") {
                declared.push(ViolationKind::MaxValue(max));
            }
            if let Some(min) = declared_number(range, "min") {
                declared.push(ViolationKind::MinValue(min));
            }
        }
        if let Some(pattern) = self
            .declared_trait(reported, PATTERN_TRAIT)
            .and_then(Value::as_str)
        {
            declared.push(ViolationKind::Pattern(pattern.to_owned()));
        }
        declared
    }

    /// The values the ENUMERATED shape the member `reported` names targets admits, in the
    /// order the model declares them — and `None` for a member the graph does not place, one it
    /// places two ways that target different shapes, and one whose target is not an enumerated
    /// shape.
    ///
    /// The value SET of an enumerated target is the one constraint
    /// [`Self::declared_constraints`] cannot answer, because Smithy 2.0 declares those values as
    /// the target shape's own MEMBERS (each carrying `@enumValue`, defaulting to the member's own
    /// name) rather than as a trait on it. A refusal that states a set — the clause a collection
    /// of enumerated elements earns, whose requirement is the element shape's whole declared set
    /// — reads it here.
    ///
    /// The ORDER is the model's own declaration order, which is what the validating walk carries
    /// on a violation of such a member too: a service that states a set in an order of its own
    /// applies that derivation to these values exactly as it applies it to the walk's.
    #[must_use]
    pub fn declared_enum_values(&self, reported: &str) -> Option<Vec<&str>> {
        let shape = self.shapes.get(self.declared_target(reported)?)?;
        if shape.get("type").and_then(Value::as_str) != Some("enum") {
            return None;
        }
        let members = shape.get("members")?.as_object()?;
        let values: Vec<&str> = members
            .iter()
            .map(|(name, member)| {
                traits_of(Some(member))
                    .and_then(|traits| traits.get(ENUM_VALUE_TRAIT))
                    .and_then(Value::as_str)
                    .unwrap_or(name.as_str())
            })
            .collect();
        (!values.is_empty()).then_some(values)
    }

    /// [`Self::declared_trait`] read against ONE operation's input alone: the traversal
    /// starts at the shape the operation named `operation` reads its request into.
    ///
    /// Two operations of one service may name the same member path at members that declare
    /// DIFFERENT constraints — a usage amount bounded in one request shape and unbounded in
    /// another — so a path read against every input at once is ambiguous and decides nothing.
    /// A caller that knows which operation was refused reads it here instead, and the rule is
    /// otherwise the same: the member's own declaration, else the one on the shape it
    /// targets, and `None` for a path this input does not place or places two ways.
    #[must_use]
    pub fn declared_trait_under(
        &self,
        operation: &str,
        reported: &str,
        trait_id: &str,
    ) -> Option<&Value> {
        let input = self.input_of(operation)?;
        let segments: Vec<&str> = reported.split('.').collect();
        let mut readings: Vec<Reading<'_>> = Vec::new();
        self.read(
            input,
            &segments,
            &mut Vec::new(),
            None,
            MAX_VARIANTS_CROSSED,
            &mut readings,
        );
        self.agreed(&readings, trait_id)
    }

    /// The shape an operation reads its request INTO: the `input` target of the operation
    /// shape whose own name is `operation`, and `None` when the model declares no such
    /// operation or several of that name.
    fn input_of(&self, operation: &str) -> Option<&str> {
        let suffix = format!("#{operation}");
        let mut named = self
            .shapes
            .iter()
            .filter(|(id, shape)| {
                id.ends_with(&suffix) && shape.get("type").and_then(Value::as_str) == Some("operation")
            })
            .filter_map(|(_, shape)| target_of(shape.get("input")));
        match (named.next(), named.next()) {
            (Some(only), None) => Some(only),
            _ => None,
        }
    }

    /// The trait `trait_id` every one of `readings` declares, where they agree on it.
    fn agreed<'graph>(
        &'graph self,
        readings: &[Reading<'graph>],
        trait_id: &str,
    ) -> Option<&'graph Value> {
        let mut declared = readings
            .iter()
            .map(|reading| reading.member.and_then(|member| self.at(member, trait_id)));
        let first = declared.next()?;
        if declared.any(|other| other != first) {
            return None;
        }
        first
    }

    /// The trait `trait_id` names on `member` itself, else on the shape `member` targets.
    ///
    /// Both live as long as the graph the member was placed in, which is what lets a reading
    /// hand its member node back.
    fn at<'graph>(&'graph self, member: &'graph Value, trait_id: &str) -> Option<&'graph Value> {
        if let Some(declared) = traits_of(Some(member)).and_then(|traits| traits.get(trait_id)) {
            return Some(declared);
        }
        let shape = self.shapes.get(target_of(Some(member))?)?;
        traits_of(Some(shape))?.get(trait_id)
    }

    /// Every reading of `reported` this shape graph admits, bounded by [`MAX_READINGS`].
    fn readings(&self, reported: &str) -> Vec<Reading<'_>> {
        let segments: Vec<&str> = reported.split('.').collect();
        let mut readings: Vec<Reading<'_>> = Vec::new();
        for input in &self.inputs {
            self.read(
                input,
                &segments,
                &mut Vec::new(),
                None,
                MAX_VARIANTS_CROSSED,
                &mut readings,
            );
        }
        readings
    }

    /// Read `segments` against the shape `shape_id` names, collecting into `readings` the
    /// full path of every traversal that consumes all of them. `walked` is the traversal so
    /// far, `entered` the member node it came through, and `variants` the budget of
    /// [`MAX_VARIANTS_CROSSED`].
    fn read<'graph>(
        &'graph self,
        shape_id: &str,
        segments: &[&str],
        walked: &mut Vec<String>,
        entered: Option<&'graph Value>,
        variants: usize,
        readings: &mut Vec<Reading<'graph>>,
    ) {
        if readings.len() >= MAX_READINGS {
            return;
        }
        // Every segment placed: this traversal is one reading of the reported path. A path
        // ends at the offending member itself, whatever kind of shape that member targets —
        // which is why this is answered BEFORE the shape is looked up: a member targeting a
        // PRELUDE shape (`smithy.api#String`, every scalar the model does not declare of its
        // own) names a shape no model's own `shapes` map holds, and a reading that ends at
        // one is as complete as any other.
        if segments.is_empty() {
            let path = path::join(walked);
            if !readings.iter().any(|reading| reading.path == path) {
                readings.push(Reading {
                    path,
                    member: entered,
                });
            }
            return;
        }
        let Some(shape) = self.shapes.get(shape_id) else {
            return;
        };
        match shape.get("type").and_then(Value::as_str) {
            Some(kind @ ("structure" | "union")) => {
                let Some(members) = shape.get("members").and_then(Value::as_object) else {
                    return;
                };
                for (name, member) in members {
                    let Some(target) = target_of(Some(member)) else {
                        continue;
                    };
                    let named = path::member(name);
                    // The member the next segment names.
                    if named == segments[0] {
                        walked.push(named.clone());
                        self.read(
                            target,
                            &segments[1..],
                            walked,
                            Some(member),
                            variants,
                            readings,
                        );
                        walked.pop();
                    }
                    // A union crossed with no segment of its own: this variant is the
                    // segment the read dropped, so it is placed without consuming one.
                    if kind == "union" && variants > 0 {
                        walked.push(named);
                        self.read(target, segments, walked, Some(member), variants - 1, readings);
                        walked.pop();
                    }
                }
            }
            // A collection step: the element's 1-based position, or the entry's key,
            // followed by the step into the collection — spelled by the framework rather
            // than restated here, so the two cannot drift.
            Some("list" | "set") => {
                let Some(position) = segments.first().and_then(|first| first.parse::<usize>().ok())
                else {
                    return;
                };
                self.read_collection(
                    shape.get("member"),
                    &path::element(position),
                    segments,
                    walked,
                    variants,
                    readings,
                );
            }
            Some("map") => {
                let Some(first) = segments.first() else {
                    return;
                };
                self.read_collection(
                    shape.get("value"),
                    &path::entry(first),
                    segments,
                    walked,
                    variants,
                    readings,
                );
            }
            // A leaf with segments still to place names nothing: this traversal is no
            // reading of the reported path.
            _ => {}
        }
    }

    /// Read `segments` on from a collection whose step into its element or value is `step`,
    /// a two-segment spelling the framework owns.
    fn read_collection<'graph>(
        &'graph self,
        element: Option<&'graph Value>,
        step: &str,
        segments: &[&str],
        walked: &mut Vec<String>,
        variants: usize,
        readings: &mut Vec<Reading<'graph>>,
    ) {
        let (Some(element), Some(target), [first, second, rest @ ..]) =
            (element, target_of(element), segments)
        else {
            return;
        };
        if step != path::join(&[(*first).to_string(), (*second).to_string()]) {
            return;
        }
        walked.push((*first).to_string());
        walked.push((*second).to_string());
        self.read(target, rest, walked, Some(element), variants, readings);
        walked.pop();
        walked.pop();
    }
}

/// The trait map a shape or a member node declares.
fn traits_of(node: Option<&Value>) -> Option<&Map<String, Value>> {
    node?.get("traits")?.as_object()
}

/// The shape id a member or an operation's input node targets.
fn target_of(node: Option<&Value>) -> Option<&str> {
    node?.get("target").and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model whose one operation reaches a member under a union, a list and a second
    /// union, so the readings below are the shape graph's and not one service's.
    const NESTED: &str = r#"{
        "smithy": "2.0",
        "shapes": {
            "example#Put": {
                "type": "operation",
                "input": { "target": "example#PutRequest" }
            },
            "example#PutRequest": {
                "type": "structure",
                "members": {
                    "name": { "target": "smithy.api#String" },
                    "body": { "target": "example#Body" },
                    "plain": { "target": "example#Plain" },
                    "entries": { "target": "example#Entries" },
                    "labels": { "target": "example#Labels" }
                }
            },
            "example#Body": {
                "type": "union",
                "members": {
                    "first": { "target": "example#First" },
                    "second": { "target": "example#Second" }
                }
            },
            "example#First": {
                "type": "structure",
                "members": {
                    "label": { "target": "smithy.api#String" },
                    "nested": { "target": "example#Plain" },
                    "items": { "target": "example#Items" }
                }
            },
            "example#Second": {
                "type": "structure",
                "members": { "other": { "target": "smithy.api#String" } }
            },
            "example#Plain": {
                "type": "structure",
                "members": { "deep": { "target": "smithy.api#String" } }
            },
            "example#Items": {
                "type": "list",
                "member": { "target": "example#Leaf" }
            },
            "example#Leaf": {
                "type": "union",
                "members": { "only": { "target": "example#Plain" } }
            },
            "example#Entries": {
                "type": "list",
                "member": { "target": "example#Plain" }
            },
            "example#Labels": {
                "type": "map",
                "key": { "target": "smithy.api#String" },
                "value": { "target": "example#Plain" }
            }
        }
    }"#;

    /// RULE: a path that crossed a union is read back as the model traverses it — the
    /// variant's own member name among the segments — while a path that already names every
    /// member of its traversal is left exactly as it is.
    #[test]
    fn a_path_is_read_as_the_model_traverses_it() {
        let paths = ModelledPaths::from_model(NESTED);
        // (case, the path the read reports, the path the model traverses)
        let rows: [(&str, &str, &str); 10] = [
            ("a top-level member", "name", "name"),
            ("a member under one union variant", "body.label", "body.first.label"),
            (
                "a member under the other variant",
                "body.other",
                "body.second.other",
            ),
            (
                "a structure two levels under a variant",
                "body.nested.deep",
                "body.first.nested.deep",
            ),
            (
                "a member under a union, a list and a second union",
                "body.items.1.member.deep",
                "body.first.items.1.member.only.deep",
            ),
            (
                "another element of the same list",
                "body.items.7.member.deep",
                "body.first.items.7.member.only.deep",
            ),
            (
                "a path that already names its variant is unchanged",
                "body.first.label",
                "body.first.label",
            ),
            (
                "a path crossing no union: a nested structure member",
                "plain.deep",
                "plain.deep",
            ),
            (
                "a path crossing no union: a member of a list element",
                "entries.2.member.deep",
                "entries.2.member.deep",
            ),
            (
                "a member no shape of this model declares",
                "somethingElse.notAMember",
                "somethingElse.notAMember",
            ),
        ];
        for (case, reported, expected) in rows {
            let actual = paths.modelled(reported);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A model whose union variants declare a member of the SAME name, one of them
    /// `@required`: a reported path that drops the variant then reads several ways, and the
    /// requirement is what tells which reading the absence was found on.
    const AMBIGUOUS: &str = r#"{
        "smithy": "2.0",
        "shapes": {
            "example#Start": {
                "type": "operation",
                "input": { "target": "example#StartRequest" }
            },
            "example#StartRequest": {
                "type": "structure",
                "members": { "content": { "target": "example#Content" } }
            },
            "example#Content": {
                "type": "union",
                "members": {
                    "documents": { "target": "example#Documents" },
                    "refinement": { "target": "example#Refinement" },
                    "report": { "target": "example#Report" }
                }
            },
            "example#Refinement": {
                "type": "structure",
                "members": {
                    "documents": {
                        "target": "example#Documents",
                        "traits": { "smithy.api#required": {} }
                    },
                    "feedback": { "target": "smithy.api#String" }
                }
            },
            "example#Report": {
                "type": "structure",
                "members": { "documents": { "target": "example#Documents" } }
            },
            "example#Documents": {
                "type": "list",
                "member": { "target": "smithy.api#String" }
            }
        }
    }"#;

    /// RULE: where the graph reads one reported path several ways, the reading whose terminal
    /// member the model REQUIRES is the one an absence was found on — and a path the graph
    /// reads one way, or none of whose readings ends at a required member, is answered exactly
    /// as the traversal answers it.
    #[test]
    fn an_absent_members_path_is_read_to_the_member_the_model_requires() {
        let paths = ModelledPaths::from_model(AMBIGUOUS);
        // (case, the path the read reports, the path the model traverses to the required
        // member)
        let rows: [(&str, &str, &str); 3] = [
            (
                "a name three variants declare, required under one of them",
                "content.documents",
                "content.refinement.documents",
            ),
            (
                "a path that already names the variant",
                "content.refinement.documents",
                "content.refinement.documents",
            ),
            (
                "a name no reading of which ends at a required member",
                "content.feedback",
                "content.refinement.feedback",
            ),
        ];
        for (case, reported, expected) in rows {
            let actual = paths.modelled_required(reported);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
        // The plain reading of the ambiguous path is unchanged, so the requirement is what
        // decided it above rather than the traversal.
        let plain = paths.modelled("content.documents");
        assert_eq!(
            plain, "content.documents",
            "case \"the plain reading\": a path the graph reads several ways is left alone, got \
             {plain:?}"
        );
    }

    /// RULE: a map entry's key is a step of the traversal too, and the key a client chose is
    /// carried through exactly as it was reported.
    #[test]
    fn a_map_entry_keeps_the_key_the_request_named() {
        let paths = ModelledPaths::from_model(NESTED);
        for (case, reported) in [
            ("a map entry's own member", "labels.chosen.member.deep"),
            ("a key carrying a dash", "labels.a-key.member.deep"),
        ] {
            let actual = paths.modelled(reported);
            assert_eq!(
                actual, reported,
                "case {case:?}: expected {reported:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the model decides, so a path it cannot read, or reads more than one way, is
    /// left exactly as reported rather than guessed at.
    #[test]
    fn a_path_the_model_cannot_place_is_left_alone() {
        // A union whose two variants both admit the same continuation: no reading of
        // `label` is the model's, so neither is chosen.
        const AMBIGUOUS: &str = r#"{
            "smithy": "2.0",
            "shapes": {
                "example#Put": {
                    "type": "operation",
                    "input": { "target": "example#PutRequest" }
                },
                "example#PutRequest": {
                    "type": "structure",
                    "members": { "body": { "target": "example#Body" } }
                },
                "example#Body": {
                    "type": "union",
                    "members": {
                        "first": { "target": "example#First" },
                        "second": { "target": "example#Second" }
                    }
                },
                "example#First": {
                    "type": "structure",
                    "members": { "label": { "target": "smithy.api#String" } }
                },
                "example#Second": {
                    "type": "structure",
                    "members": { "label": { "target": "smithy.api#String" } }
                }
            }
        }"#;
        let paths = ModelledPaths::from_model(AMBIGUOUS);
        let actual = paths.modelled("body.label");
        assert_eq!(
            actual, "body.label",
            "case \"two variants admit the same member\": expected the reported path, got \
             {actual:?}"
        );
        let placed = paths.modelled("body.first.label");
        assert_eq!(
            placed, "body.first.label",
            "case \"the variant already named\": expected the reported path, got {placed:?}"
        );
    }

    /// RULE: a model that cannot be read leaves every path alone, so the framework's own
    /// spelling stands rather than one mangled by accident.
    #[test]
    fn an_unreadable_model_leaves_every_path_alone() {
        for (case, model) in [
            ("not JSON at all", "{"),
            ("JSON carrying no shapes", r#"{"smithy":"2.0"}"#),
            ("an empty document", ""),
        ] {
            let paths = ModelledPaths::from_model(model);
            let actual = paths.modelled("body.items.1.member.deep");
            assert_eq!(
                actual, "body.items.1.member.deep",
                "case {case:?}: expected the reported path, got {actual:?}"
            );
        }
    }

    /// A model declaring one constraint trait on a member itself, one on the shape a member
    /// targets, and two union variants that bound the same member name differently.
    const BOUNDED: &str = r#"{
        "smithy": "2.0",
        "shapes": {
            "example#Put": {
                "type": "operation",
                "input": { "target": "example#PutRequest" }
            },
            "example#PutRequest": {
                "type": "structure",
                "members": {
                    "ratio": { "target": "example#Ratio" },
                    "count": {
                        "target": "smithy.api#Integer",
                        "traits": { "smithy.api#range": { "min": 1, "max": 100 } }
                    },
                    "plain": { "target": "smithy.api#String" },
                    "body": { "target": "example#Body" },
                    "entries": { "target": "example#Entries" }
                }
            },
            "example#Ratio": {
                "type": "float",
                "traits": { "smithy.api#range": { "min": 0.0, "max": 2.0 } }
            },
            "example#Other": {
                "type": "float",
                "traits": { "smithy.api#range": { "min": 0.0, "max": 1.0 } }
            },
            "example#Body": {
                "type": "union",
                "members": {
                    "first": { "target": "example#First" },
                    "second": { "target": "example#Second" }
                }
            },
            "example#First": {
                "type": "structure",
                "members": { "ratio": { "target": "example#Ratio" } }
            },
            "example#Second": {
                "type": "structure",
                "members": { "ratio": { "target": "example#Other" } }
            },
            "example#Entries": {
                "type": "list",
                "member": { "target": "example#Ratio" }
            }
        }
    }"#;

    /// RULE: the trait a refusal reads off a member is the one the MODEL declares at the
    /// member the reported path names — on the member itself, else on the shape it targets —
    /// and a path the graph reads two ways with different declarations declares nothing, the
    /// same rule [`ModelledPaths::modelled`] follows.
    #[test]
    fn a_declared_trait_is_read_off_the_member_the_path_names() {
        let paths = ModelledPaths::from_model(BOUNDED);
        // (case, the path the walk reports, the trait the model declares there)
        let rows: [(&str, &str, Option<&str>); 7] = [
            (
                "a member whose target shape declares it",
                "ratio",
                Some(r#"{"min":0.0,"max":2.0}"#),
            ),
            (
                "a member that declares it itself",
                "count",
                Some(r#"{"min":1,"max":100}"#),
            ),
            (
                "a member under a named union variant",
                "body.first.ratio",
                Some(r#"{"min":0.0,"max":2.0}"#),
            ),
            (
                "an element of a bounded list",
                "entries.2.member",
                Some(r#"{"min":0.0,"max":2.0}"#),
            ),
            (
                "a path two variants bound differently",
                "body.ratio",
                None,
            ),
            ("a member declaring no such trait", "plain", None),
            ("a member no shape of this model declares", "nothing", None),
        ];
        for (case, reported, expected) in rows {
            let actual = paths.declared_trait(reported, "smithy.api#range").cloned();
            let expected: Option<Value> = expected.map(|declared| {
                serde_json::from_str(declared).expect("the expected trait is JSON")
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A model whose two operations name one member path at members bounded differently, and
    /// a third whose name no operation carries.
    const TWO_OPERATIONS: &str = r#"{
        "smithy": "2.0",
        "shapes": {
            "example#Price": {
                "type": "operation",
                "input": { "target": "example#PriceRequest" }
            },
            "example#PriceRequest": {
                "type": "structure",
                "members": { "amount": { "target": "example#Amount" } }
            },
            "example#Store": {
                "type": "operation",
                "input": { "target": "example#StoreRequest" }
            },
            "example#StoreRequest": {
                "type": "structure",
                "members": { "amount": { "target": "example#Other" } }
            },
            "example#Amount": {
                "type": "double",
                "traits": { "smithy.api#range": { "min": 0.0 } }
            },
            "example#Other": {
                "type": "double",
                "traits": { "smithy.api#range": { "min": 1.5 } }
            }
        }
    }"#;

    /// RULE: the trait read UNDER one operation is the one the model declares at the member
    /// that operation's own input places the path at — so two operations naming one path at
    /// members bounded differently each read their own, and an operation the model does not
    /// declare reads nothing.
    #[test]
    fn a_declared_trait_is_read_under_the_operation_that_was_called() {
        let paths = ModelledPaths::from_model(TWO_OPERATIONS);
        // (case, the operation, the path the walk reports, the trait declared there)
        let rows: [(&str, &str, &str, Option<&str>); 5] = [
            ("the first operation", "Price", "amount", Some(r#"{"min":0.0}"#)),
            ("the second operation", "Store", "amount", Some(r#"{"min":1.5}"#)),
            (
                "a path the named operation's input does not place",
                "Price",
                "quantity",
                None,
            ),
            ("an operation the model does not declare", "Erase", "amount", None),
            ("no operation name at all", "", "amount", None),
        ];
        for (case, operation, reported, expected) in rows {
            let actual = paths
                .declared_trait_under(operation, reported, "smithy.api#range")
                .cloned();
            let expected: Option<Value> = expected.map(|declared| {
                serde_json::from_str(declared).expect("the expected trait is JSON")
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
