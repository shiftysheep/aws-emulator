// SPDX-License-Identifier: CC0-1.0

//! How this service STATES a violation of a rule its own MODEL declares: the member path a
//! refusal names the violation at, and the phrase the violated constraint is stated with.
//!
//! The violations themselves come from the framework's own machinery — the protocol's
//! deserializer finds a `@required` member absent while READING a request, its constraint
//! walk finds a value outside a declared bound by walking what was read — so nothing about
//! WHAT counts as a violation is restated here. What is here is the two things a refusal
//! says about one: WHERE the violation is, and WHAT rule it broke.
//!
//! # Where the violation is
//!
//! The walk reports a member by the path it took to reach the value, in its own vocabulary:
//! each member in lowerCamel, and each step into a collection as the element's 1-BASED
//! position followed by a synthetic `member` step (`dashManifests.1.member.profile`).
//! Neither spelling is a path through the document the caller sent — there is no `1.member`
//! key in that document — so a client cannot map such a path back to the field it submitted.
//!
//! This service reports the member the way the REQUEST names it, which it reads off the
//! model ([`declared_member`]): the top-level member under the name it travels on the wire
//! (its `@jsonName`, or the query parameter it is bound to), each member below it under the
//! name the model declares it with, and a step into a collection as the element's 0-BASED
//! position in brackets on the collection member itself — dropped entirely when the ELEMENT
//! is what failed, because the element is reported at the collection member's own path. The
//! `message` spells that same path in snake case, as it spells every other member this
//! service attributes a violation to.
//!
//! # What rule it broke
//!
//! One verb phrase per constraint class ([`constraint_phrase`]), with the member supplied by
//! the `errors` key the envelope states it under. Two of them are worth stating here:
//!
//! * a value outside a member's declared value set is stated as the declared values,
//!   QUOTED, in the order this API states them ([`value_set_phrase`]);
//! * a member the model REQUIRES whose value is outside that set carries no value the model
//!   admits, so the refusal states the presence violation as well as the value-set one, the
//!   presence violation first ([`modelled_constraint_refusal`]).

use std::sync::LazyLock;

use serde_json::{Map, Value};

use super::*;

/// This service's Smithy model, taken from the copy this crate's build script writes out of
/// the SAME file this crate's shapes are generated from: that model's WIRE FACTS, carried as
/// one DEFLATE stream and inflated on the first read rather than held expanded in the
/// read-only data of every binary this crate is linked into.
///
/// WHERE a member sits and whether the model requires it are the model's own facts, so they
/// are read off the model rather than restated here as a list of member names: a restated
/// list goes stale the moment the model changes, and this crate's shapes are generated from
/// the very file this copy is made of.
static MODEL: smithy_model_embed::CompressedModel =
    smithy_model_embed::CompressedModel::new(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/com-amazonaws-mediapackagevod-mediapackagevod.json.deflate"
    )));

/// The model's shapes, by absolute shape id, parsed ONCE — on the first request this service
/// refuses, and never for one it serves.
static SHAPES: LazyLock<Map<String, Value>> = LazyLock::new(|| {
    match serde_json::from_str::<Value>(MODEL.as_str()) {
        Ok(Value::Object(mut model)) => match model.remove("shapes") {
            Some(Value::Object(shapes)) => shapes,
            _ => Map::new(),
        },
        // A model this crate's own shapes were generated from parses; one that did not
        // places no path, and a path the model cannot place is stated as the walk spelled it.
        _ => Map::new(),
    }
});

/// The trait a model writes on a member that a request must carry a value for.
const REQUIRED_TRAIT: &str = "smithy.api#required";

/// The Smithy member name the walk writes for the step INTO a collection
/// (`<list>.<1-based position>.member`, `<map>.<key>.member`). It names a position, not a
/// member of anything.
const COLLECTION_STEP: &str = "member";

/// The phrase a member that carries NO value is refused with.
///
/// A member the request left out, one it sent empty, and one whose value is outside the set
/// the model declares for it all fail the same presence rule — none of them carries a value
/// this service can take — so all three are refused with the one phrase.
pub const NO_VALUE_PHRASE: &str = "is missing";

/// This service's refusal of a request that broke a rule the MODEL declares, built from the
/// violations the framework's own boundary walk found, or `None` when it found none.
///
/// The envelope is the one every other parameter violation of this service travels in —
/// HTTP 422 `UnprocessableEntityException` with `message` and the per-attribute `errors`
/// map — so a declared rule and a rule a handler checks itself are answered alike: the
/// caller reads one body whichever found the violation. Every violation of the request is
/// carried, keyed by the member's own request path, because a request's parameters are
/// validated together.
///
/// A member the model REQUIRES whose value is outside the set it declares is stated TWICE:
/// a value outside that set is no value of the member at all, so the member carries none,
/// and the refusal states the presence violation (first) beside the value-set one. Both are
/// attributed to the one member, so a client rendering per field reads both under its key.
pub fn modelled_constraint_refusal(
    violations: &[Violation],
    input_schema: &Schema,
) -> Option<crate::scaffolded::UnprocessableEntity> {
    let mut stated: Vec<(String, String)> = Vec::new();
    for violation in violations {
        let member = stated_member(violation, input_schema);
        if member.required && matches!(violation.kind, ViolationKind::EnumValue(_)) {
            stated.push((member.attribute.clone(), NO_VALUE_PHRASE.to_string()));
        }
        stated.push((member.attribute, constraint_phrase(violation, input_schema)));
    }
    crate::scaffolded::UnprocessableEntity::members(stated)
}

/// The phrase one violated modelled constraint is stated with, worded as every other refused
/// member of this service is worded: the rule alone, with the member supplied by the `errors`
/// key the envelope states it under.
///
/// A numeric bound is stated as the member's whole published range when the model declares
/// both of its ends ([`between_phrase`]), rather than as only the end this value fell
/// outside, so the caller is told the bound to satisfy instead of the half it broke.
fn constraint_phrase(violation: &Violation, input_schema: &Schema) -> String {
    match &violation.kind {
        ViolationKind::MissingRequiredMember => NO_VALUE_PHRASE.to_string(),
        ViolationKind::MinValue(min) => declared_range(&violation.path, input_schema)
            .unwrap_or_else(|| format!("must be greater than or equal to {min}")),
        ViolationKind::MaxValue(max) => declared_range(&violation.path, input_schema)
            .unwrap_or_else(|| format!("must be less than or equal to {max}")),
        ViolationKind::MinLength(min) => {
            format!("must have length greater than or equal to {min}")
        }
        ViolationKind::MaxLength(max) => format!("must have length less than or equal to {max}"),
        ViolationKind::Pattern(pattern) => format!("must satisfy the pattern {pattern}"),
        ViolationKind::EnumValue(values) => value_set_phrase(values),
        ViolationKind::UniqueItems => "must not carry a repeated entry".to_string(),
        // `ViolationKind` is `#[non_exhaustive]`: a class the framework adds later says
        // what little can be said about it rather than going unreported.
        _ => "is not valid".to_string(),
    }
}

/// The phrase a value outside a member's declared value set is stated with: the values the
/// model declares, each QUOTED, between brackets, in the order this API states them.
///
/// The values are the model's own, read off the violation the framework reports rather than
/// restated here.
fn value_set_phrase(values: &[String]) -> String {
    let quoted: Vec<String> = stated_order(values)
        .into_iter()
        .map(|value| format!("'{value}'"))
        .collect();
    format!("must be in [{}]", quoted.join(", "))
}

/// The two values of a SPEKE 2.0 preset set that name the WHOLE encryption contract: one
/// content key for every track of the stream, or no encryption at all. The numbered presets
/// beside them each name a SPLIT of that contract across track groups.
///
/// `EncryptionContractConfiguration`'s documentation states what these two settle for the
/// whole stream ("The encryption contract defines which content keys are used to encrypt the
/// audio and video tracks in your stream").
const WHOLE_CONTRACT_PRESETS: [&str; 2] = ["SHARED", "UNENCRYPTED"];

/// A declared value set in the order this API STATES it in a refusal.
///
/// For a plain enumeration that is the order the model declares the values in, which is the
/// order the framework reports a violated set in (`Profile` reports as `NONE` then
/// `HBBTV_1_5`, the order `smithy_query(query="shape",shape="Profile")` lists) and the order
/// this hands back unchanged. A SPEKE 2.0 PRESET set — one carrying both
/// [`WHOLE_CONTRACT_PRESETS`] beside the numbered presets — this API states with those two
/// values first, the whole-contract choices ahead of the presets that split the contract up,
/// where the model declares the numbered presets first. Only the ORDER is decided here; which
/// values a set holds is the model's, read off the violation the framework reports.
fn stated_order(values: &[String]) -> Vec<&str> {
    let declared: Vec<&str> = values.iter().map(String::as_str).collect();
    let whole: Vec<&str> = WHOLE_CONTRACT_PRESETS
        .into_iter()
        .filter(|value| declared.contains(value))
        .collect();
    if whole.len() < WHOLE_CONTRACT_PRESETS.len() || whole.len() == declared.len() {
        return declared;
    }
    whole
        .into_iter()
        .chain(
            declared
                .into_iter()
                .filter(|value| !WHOLE_CONTRACT_PRESETS.contains(value)),
        )
        .collect()
}

/// The whole bound the member at `path` publishes, when the model states a `@range` with
/// BOTH ends on it; `None` for a one-ended range and for a member whose bound this reader
/// cannot place (one inside a nested shape).
fn declared_range(path: &str, input_schema: &Schema) -> Option<String> {
    let range = input_member(path, input_schema)?
        .traits()?
        .get(&RangeTrait::TRAIT_ID)?
        .as_any()
        .downcast_ref::<RangeTrait>()
        .copied()?;
    match (range.min, range.max) {
        (Some(min), Some(max)) => Some(between_phrase(bound(min), bound(max))),
        _ => None,
    }
}

/// A `@range` bound as a phrase states it: an integral bound without a trailing `.0`, a
/// fractional one with its decimals — the rendering the framework gives the same bound when
/// it reports the violation itself.
fn bound(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// The top-level input member a violation path starts at, matched by the lowerCamel spelling
/// the constraint walk gives a path segment. `None` when no member of the input shape has
/// that name.
fn input_member<'a>(path: &str, input_schema: &'a Schema) -> Option<&'a Schema> {
    let segment = path.split('.').next()?;
    input_schema.members().iter().copied().find(|member| {
        member
            .member_name()
            .is_some_and(|name| lower_camel(name) == segment)
    })
}

/// The member a violation is about, as a refusal of this service names it.
#[derive(Debug, Clone)]
struct StatedMember {
    /// The `errors` key the violation is attributed to: the member's path through the
    /// request, which the `message` spells in snake case.
    attribute: String,
    /// Whether the model declares the member `@required`, so a value it cannot take leaves
    /// the member carrying none.
    required: bool,
}

/// The member `violation` is about, read off the model, or — for a path the model cannot
/// place — the path exactly as the walk spelled it, which states a member rather than
/// nothing.
fn stated_member(violation: &Violation, input_schema: &Schema) -> StatedMember {
    let input_shape = input_schema.shape_id().to_string();
    declared_member(&input_shape, &violation.path).unwrap_or(StatedMember {
        attribute: violation.path.clone(),
        required: false,
    })
}

/// The member a violation path names, as the MODEL declares it: the path the request itself
/// names that member by, and whether the model requires it.
///
/// Each segment is read against the shape reached so far. A named segment is a member of that
/// shape, matched in the one lowerCamel spelling every violation path is written in (the same
/// casing the walk that produced the path applies). A segment that steps INTO a collection —
/// a list element's 1-based position or a map entry's key, each followed by
/// [`COLLECTION_STEP`] where the path descends through it — names a POSITION rather than a
/// member, so it is reported on the collection member itself: bracketed onto it when the path
/// descends into the element, and not at all when the element is what failed.
///
/// `None` for a path the model cannot place, which the caller states as the walk spelled it.
fn declared_member(input_shape: &str, path: &str) -> Option<StatedMember> {
    let shapes = &*SHAPES;
    let mut shape = shapes.get(input_shape)?;
    let mut attribute = String::new();
    let mut required = false;
    let mut segments = path.split('.').peekable();
    while let Some(segment) = segments.next() {
        let declaration = match shape_type(shape)? {
            collection @ ("list" | "map") => {
                if segments.peek() == Some(&COLLECTION_STEP) {
                    segments.next();
                }
                if segments.peek().is_some() {
                    attribute.push_str(&position(segment, collection));
                }
                // A position is no member of anything, so nothing about it is required.
                required = false;
                shape.get(if collection == "list" { "member" } else { "value" })?
            }
            _ => {
                let (name, declaration) = members_of(shape)?
                    .iter()
                    .find(|(name, _)| lower_camel(name) == segment)?;
                if attribute.is_empty() {
                    attribute.push_str(&wire_member_name(name, declaration));
                } else {
                    attribute.push('.');
                    attribute.push_str(name);
                }
                required = declares(declaration, REQUIRED_TRAIT);
                declaration
            }
        };
        if segments.peek().is_some() {
            shape = target_of(shapes, declaration)?;
        }
    }
    (!attribute.is_empty()).then_some(StatedMember {
        attribute,
        required,
    })
}

/// A position inside a collection as a member path names it: a list element's 0-BASED
/// position in brackets, and a map entry's own key in brackets.
///
/// The walk counts list elements from one; a request's own document counts them from zero, so
/// the position is restated in the document's own counting. A key is the caller's own and is
/// carried as it was sent.
fn position(segment: &str, collection: &str) -> String {
    if collection != "list" {
        return format!("[{segment}]");
    }
    match segment.parse::<usize>() {
        Ok(position) => format!("[{}]", position.saturating_sub(1)),
        Err(_) => format!("[{segment}]"),
    }
}

/// A shape's `type`, as the model spells it.
fn shape_type(shape: &Value) -> Option<&str> {
    shape.get("type")?.as_str()
}

/// The members a structure shape declares, in the one order this reader never depends on: a
/// member is found by NAME here, and the one thing an order could decide — which values a
/// value set is stated in — is read off the violation instead.
fn members_of(shape: &Value) -> Option<&Map<String, Value>> {
    shape.get("members")?.as_object()
}

/// The shape a member declaration targets.
fn target_of<'m>(shapes: &'m Map<String, Value>, declaration: &Value) -> Option<&'m Value> {
    shapes.get(declaration.get("target")?.as_str()?)
}

/// Does this member declaration carry `trait_id`?
fn declares(declaration: &Value, trait_id: &str) -> bool {
    declaration
        .get("traits")
        .and_then(|traits| traits.get(trait_id))
        .is_some()
}

/// The name a TOP-LEVEL member travels under on the wire: its `@jsonName` when the model
/// declares one, else the `@httpQuery` parameter it is bound to, else the lowerCamel of its
/// member name.
fn wire_member_name(name: &str, declaration: &Value) -> String {
    let traits = declaration.get("traits");
    for binding in ["smithy.api#jsonName", "smithy.api#httpQuery"] {
        if let Some(wire) = traits
            .and_then(|traits| traits.get(binding))
            .and_then(Value::as_str)
            .filter(|wire| !wire.is_empty())
        {
            return wire.to_string();
        }
    }
    lower_camel(name)
}

/// `name` with its first character lowercased — the spelling the constraint walk gives a
/// member's path segment (`MaxResults` -> `maxResults`).
fn lower_camel(name: &str) -> String {
    let mut characters = name.chars();
    match characters.next() {
        Some(first) => first.to_lowercase().chain(characters).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    //! The two halves of a refusal built from a violation the framework found: the phrase
    //! each constraint CLASS is stated with, and the member path the `errors` map keys it
    //! under. Both are driven over a table here because only some of the classes are
    //! reachable through this model's wire surface — the rest are what this service would say
    //! about a constraint the model does not declare today. The end-to-end envelope is pinned
    //! on the wire in `tests/all/modelled_constraint_refusals.rs`, and the paths and clauses
    //! of a nested violation in `tests/all/nested_constraint_violation_paths.rs`.

    use super::*;

    /// One violation as the framework's walk reports it: the member path it names, and what
    /// was violated. The value echo is left unset, because no phrase this service states
    /// quotes it.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: None,
            sensitive: false,
        }
    }

    /// Every constraint class is stated as one verb phrase about the member, and a numeric
    /// bound the model states at both ends is stated whole.
    #[test]
    fn every_constraint_class_is_stated_as_one_phrase_about_the_member() {
        let listing = crate::ops::types::LIST_ASSETS_INPUT_SCHEMA;
        // (case, the violation the framework found, the phrase this service states)
        let rows: [(&str, Violation, String); 9] = [
            (
                "an absent required member",
                violation("packagingGroupId", ViolationKind::MissingRequiredMember),
                NO_VALUE_PHRASE.to_string(),
            ),
            (
                "a value under the member's published range",
                violation("maxResults", ViolationKind::MinValue("1".to_string())),
                between_phrase(MIN_PAGE_SIZE, MAX_PAGE_SIZE),
            ),
            (
                "a value over the member's published range",
                violation("maxResults", ViolationKind::MaxValue("1000".to_string())),
                between_phrase(MIN_PAGE_SIZE, MAX_PAGE_SIZE),
            ),
            (
                "a minimum the model states alone",
                violation("nextToken", ViolationKind::MinValue("3".to_string())),
                "must be greater than or equal to 3".to_string(),
            ),
            (
                "a maximum the model states alone",
                violation("nextToken", ViolationKind::MaxValue("7".to_string())),
                "must be less than or equal to 7".to_string(),
            ),
            (
                "a length minimum",
                violation("nextToken", ViolationKind::MinLength(1)),
                "must have length greater than or equal to 1".to_string(),
            ),
            (
                "a length maximum",
                violation("nextToken", ViolationKind::MaxLength(256)),
                "must have length less than or equal to 256".to_string(),
            ),
            (
                "a pattern",
                violation("nextToken", ViolationKind::Pattern("^[a-z]+$".to_string())),
                "must satisfy the pattern ^[a-z]+$".to_string(),
            ),
            (
                "an enumerated value set",
                violation(
                    "nextToken",
                    ViolationKind::EnumValue(vec!["NONE".to_string(), "SEGMENTS".to_string()]),
                ),
                "must be in ['NONE', 'SEGMENTS']".to_string(),
            ),
        ];

        for (case, found, expected) in rows {
            let actual = constraint_phrase(&found, listing);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            // And the whole refusal states that one phrase twice: as the member's entry in
            // the `errors` map, and as the message's own attribution.
            let refusal = modelled_constraint_refusal(std::slice::from_ref(&found), listing)
                .unwrap_or_else(|| panic!("case {case:?}: a violation is a refusal"));
            assert_eq!(
                refusal.errors.get(&found.path),
                Some(&vec![expected.clone()]),
                "case {case:?}: expected the phrase attributed to {:?}, got {:?}",
                found.path,
                refusal.errors
            );
        }

        // Nothing violated is no refusal: a request that satisfies the model is not refused
        // by this path at all.
        let nothing = modelled_constraint_refusal(&[], listing);
        assert!(
            nothing.is_none(),
            "case no violations: expected None, got {nothing:?}"
        );
    }

    /// A violation path is keyed by the path the REQUEST names the member by: the top-level
    /// member under its wire name, each member below it under the name the model declares,
    /// and an element's position bracketed 0-based onto the collection member — with an
    /// unplaceable path keyed as the walk spelled it.
    #[test]
    fn a_violation_is_keyed_by_the_members_request_path() {
        let listing = crate::ops::types::LIST_ASSETS_INPUT_SCHEMA;
        let create = crate::ops::types::CREATE_PACKAGING_CONFIGURATION_INPUT_SCHEMA;
        // (case, the input shape the violation was found on, the walk's path, the key)
        let rows: [(&str, &Schema, &str, &str); 10] = [
            (
                "a query parameter",
                listing,
                PAGE_SIZE_QUERY,
                PAGE_SIZE_QUERY,
            ),
            ("another query parameter", listing, "nextToken", "nextToken"),
            (
                "a body member",
                create,
                "packagingGroupId",
                "packagingGroupId",
            ),
            (
                "a member of a nested structure",
                create,
                "hlsPackage.hlsManifests",
                "hlsPackage.HlsManifests",
            ),
            (
                "a member of a structure inside a list element",
                create,
                "hlsPackage.hlsManifests.1.member.manifestName",
                "hlsPackage.HlsManifests[0].ManifestName",
            ),
            (
                "a later list element",
                create,
                "dashPackage.dashManifests.4.member.profile",
                "dashPackage.DashManifests[3].Profile",
            ),
            (
                "a list element that is itself what failed",
                create,
                "dashPackage.periodTriggers.1.member",
                "dashPackage.PeriodTriggers",
            ),
            (
                "a member several structures down",
                create,
                "cmafPackage.encryption.spekeKeyProvider.encryptionContractConfiguration.\
                 presetSpeke20Audio",
                "cmafPackage.Encryption.SpekeKeyProvider.EncryptionContractConfiguration.\
                 PresetSpeke20Audio",
            ),
            (
                "a member inside a list element of another block",
                create,
                "mssPackage.mssManifests.2.member.streamSelection.streamOrder",
                "mssPackage.MssManifests[1].StreamSelection.StreamOrder",
            ),
            (
                "a path naming no member of the shape",
                listing,
                "notAMember",
                "notAMember",
            ),
        ];

        for (case, schema, path, expected) in rows {
            let actual = stated_member(&violation(path, ViolationKind::UniqueItems), schema);
            assert_eq!(
                actual.attribute, expected,
                "case {case:?}: expected the key {expected:?}, got {:?}",
                actual.attribute
            );
        }
    }

    /// Whether the model requires the member a path names is read off the model, so a value
    /// set violated on a required member states the presence violation beside it and one on
    /// an optional member states the value set alone.
    #[test]
    fn a_required_member_with_no_admissible_value_states_both_violations() {
        let create = crate::ops::types::CREATE_PACKAGING_CONFIGURATION_INPUT_SCHEMA;
        // The sets as the model declares them, in its own declaration order — which is the
        // order the framework reports a violated set in
        // (`smithy_query(query="shape",shape="PresetSpeke20Audio,StreamOrder,Profile")`).
        let audio: &[&str] = &[
            "PRESET-AUDIO-1",
            "PRESET-AUDIO-2",
            "PRESET-AUDIO-3",
            "SHARED",
            "UNENCRYPTED",
        ];
        let order: &[&str] = &[
            "ORIGINAL",
            "VIDEO_BITRATE_ASCENDING",
            "VIDEO_BITRATE_DESCENDING",
        ];
        let profile: &[&str] = &["NONE", "HBBTV_1_5"];
        let values = |declared: &[&str]| {
            ViolationKind::EnumValue(declared.iter().map(|value| (*value).to_string()).collect())
        };
        // One row: the path the walk reported, the set the model declares for that member,
        // whether the model requires it, and the clauses the refusal states.
        struct Row {
            case: &'static str,
            path: &'static str,
            declared: &'static [&'static str],
            required: bool,
            clauses: &'static [&'static str],
        }
        let rows: [Row; 3] = [
            Row {
                case: "a required member of a nested structure",
                path: "cmafPackage.encryption.spekeKeyProvider.encryptionContractConfiguration.\
                       presetSpeke20Audio",
                declared: audio,
                required: true,
                clauses: &[
                    NO_VALUE_PHRASE,
                    "must be in ['SHARED', 'UNENCRYPTED', 'PRESET-AUDIO-1', 'PRESET-AUDIO-2', \
                     'PRESET-AUDIO-3']",
                ],
            },
            Row {
                case: "an optional member inside a list element",
                path: "hlsPackage.hlsManifests.1.member.streamSelection.streamOrder",
                declared: order,
                required: false,
                clauses: &[
                    "must be in ['ORIGINAL', 'VIDEO_BITRATE_ASCENDING', \
                     'VIDEO_BITRATE_DESCENDING']",
                ],
            },
            Row {
                case: "an optional member of a nested structure",
                path: "dashPackage.dashManifests.1.member.profile",
                declared: profile,
                required: false,
                clauses: &["must be in ['NONE', 'HBBTV_1_5']"],
            },
        ];

        for row in rows {
            let case = row.case;
            let found = violation(row.path, values(row.declared));
            let member = stated_member(&found, create);
            assert_eq!(
                member.required, row.required,
                "case {case:?}: expected required {}, got {}",
                row.required, member.required
            );
            let refusal = modelled_constraint_refusal(std::slice::from_ref(&found), create)
                .unwrap_or_else(|| panic!("case {case:?}: a violation is a refusal"));
            let stated: Vec<String> = row
                .clauses
                .iter()
                .map(|clause| (*clause).to_string())
                .collect();
            assert_eq!(
                refusal.errors.get(&member.attribute),
                Some(&stated),
                "case {case:?}: expected {stated:?} attributed to {:?}, got {:?}",
                member.attribute,
                refusal.errors
            );
        }
    }
}
