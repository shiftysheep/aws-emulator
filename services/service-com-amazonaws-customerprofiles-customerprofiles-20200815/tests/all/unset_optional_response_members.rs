// SPDX-License-Identifier: CC0-1.0

//! What a SUCCESS body carries: the members the service set, and nothing else.
//!
//! The rule under test: a success body reports what this service HOLDS for each member — the
//! value a request supplied and the store kept, or the service's own default where it applies
//! one — and never a value it does not hold. An optional container no write ever set is absent
//! from the body rather than serialized as an empty one, and the message member of a response
//! that declares one is reported either as the sentence the answer words or as an explicit
//! null, never as a word the service does not say.
//!
//! Three surfaces are asserted against that one rule, each over a SET of inputs:
//!
//! * `DeleteSegmentDefinition`, whose `Message` is an optional member this operation leaves
//!   unset, so the completed delete reports it as an explicit null — absent to a client —
//!   rather than as a word the service does not say;
//! * the event trigger's `EventTriggerLimits`, which the create holds in the trigger's record
//!   — the policy the request stated, or the service's default for a create that stated none —
//!   and which the create and every later read report alike;
//! * `GetSegmentMembership`'s nested `Profile$Attributes`, absent for a profile no write ever
//!   handed an attribute map and present — the empty map included — for one a write did.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees; the HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, Emulator};
use crate::profile_objects::put_object_type;

/// `DeleteSegmentDefinition` over the wire:
/// `DELETE /domains/{DomainName}/segment-definitions/{SegmentDefinitionName}`.
async fn delete_definition(emulator: &Emulator, domain: &str, name: &str) -> (u16, Value) {
    emulator
        .send(
            "DELETE",
            &format!("/domains/{domain}/segment-definitions/{name}"),
            None,
        )
        .await
}

/// `CreateSegmentDefinition` over the wire:
/// `POST /domains/{DomainName}/segment-definitions/{SegmentDefinitionName}`.
async fn create_definition(emulator: &Emulator, domain: &str, name: &str, body: Value) {
    let (status, created) = emulator
        .post(&format!("/domains/{domain}/segment-definitions/{name}"), body)
        .await;
    assert_eq!(
        status, 200,
        "case {name:?}: expected CreateSegmentDefinition 200, got {status} {created:?}"
    );
}

/// Criteria selecting the profiles whose `LastName` is `value`: one group over one profile
/// attribute.
fn criteria_on_last_name(value: &str) -> Value {
    json!({
        "Include": "ALL",
        "Groups": [{
            "Type": "ALL",
            "SourceType": "ALL",
            "Dimensions": [{ "ProfileAttributes": {
                "LastName": { "DimensionType": "INCLUSIVE", "Values": [value] },
            }}],
        }],
    })
}

/// RULE: a completed `DeleteSegmentDefinition` words no message —
/// `DeleteSegmentDefinitionResponse$Message` is an optional member this operation does not
/// set, so the response reports it as an explicit null, which is how this service reports
/// every message member it words none of, and which reaches a client as a message that is
/// absent. The removal itself is reported by the 200.
///
/// The rows span what the rule generalises over: the kind of criteria the deleted definition
/// was created from, how long its name is (both published bounds of the `{...Name}` label:
/// `name` is `@length(min: 1, max: 64)` with `@pattern ^[a-zA-Z0-9_-]+$`), its charset, and
/// whether the domain holds other definitions beside it.
#[tokio::test]
async fn a_completed_segment_definition_delete_words_no_message() {
    let emulator = Emulator::new();
    emulator.create_domain("nomessagedom", 90).await;

    // (case, SegmentDefinitionName, create body)
    let rows: Vec<(&str, String, Value)> = vec![
        (
            "a classic definition on a profile attribute",
            "Loyal_Customers".to_string(),
            json!({
                "DisplayName": "Loyal customers",
                "SegmentGroups": criteria_on_last_name("Lovelace"),
            }),
        ),
        (
            "an enhanced definition built from a SQL query",
            "sql-segment".to_string(),
            json!({
                "DisplayName": "Everyone the query returns",
                "Description": "an enhanced segment",
                "SegmentSqlQuery": "select profile_id from profiles",
            }),
        ),
        (
            "the shortest name the model admits",
            "S".to_string(),
            json!({
                "DisplayName": "one character",
                "SegmentGroups": criteria_on_last_name("Turing"),
            }),
        ),
        (
            "the longest name the model admits",
            "s".repeat(64),
            json!({
                "DisplayName": "sixty-four characters",
                "SegmentGroups": criteria_on_last_name("Hopper"),
            }),
        ),
        (
            "a tagged definition named with the charset's digits and hyphen",
            "seg-9_X".to_string(),
            json!({
                "DisplayName": "Tagged",
                "SegmentGroups": criteria_on_last_name("Babbage"),
                "Tags": { "team": "profiles" },
            }),
        ),
    ];

    // Every definition is created first, so each delete removes one out of a domain that
    // holds several.
    for (_, name, body) in &rows {
        create_definition(&emulator, "nomessagedom", name, body.clone()).await;
    }

    for (case, name, _) in &rows {
        let (status, body) = delete_definition(&emulator, "nomessagedom", name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteSegmentDefinition 200, got {status} {body:?}"
        );
        assert_eq!(
            body.get("Message"),
            Some(&Value::Null),
            "case {case:?}: expected the success to report Message as an explicit null, \
             got {body:?}"
        );
        // Nothing else is reported: the delete words no message and states no other member.
        assert_eq!(
            body.as_object().map(::serde_json::Map::len),
            Some(1),
            "case {case:?}: expected the message member to be the whole payload, got {body:?}"
        );

        // The answer is backed by the delete: the definition is gone, and a read of it
        // is the absent resource the request addressed.
        let (status, read) = emulator
            .send(
                "GET",
                &format!("/domains/nomessagedom/segment-definitions/{name}"),
                None,
            )
            .await;
        assert_eq!(
            (status, error_code(&read)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected the deleted definition to read back absent, \
             got {status} {read:?}"
        );
    }
}

/// `CreateEventTrigger` over the wire:
/// `POST /domains/{DomainName}/event-triggers/{EventTriggerName}`.
async fn create_trigger(
    emulator: &Emulator,
    domain: &str,
    name: &str,
    body: Value,
) -> (u16, Value) {
    emulator
        .post(&format!("/domains/{domain}/event-triggers/{name}"), body)
        .await
}

/// One `EventTriggerConditions` entry, as every event-trigger suite spells one: a dimension
/// comparing a field against a value.
fn trigger_condition() -> Value {
    json!({
        "EventTriggerDimensions": [{
            "ObjectAttributes": [{
                "Source": "source",
                "FieldName": "Amount",
                "ComparisonOperator": "GREATER_THAN",
                "Values": ["100"],
            }],
        }],
        "LogicalOperator": "ALL",
    })
}

/// The invocation limits a trigger created without any of its own is held under: ten
/// destination invocations per profile per day, with no ingestion-latency bound. Written out
/// here rather than taken from the crate's own constant, so a change to the policy has to be
/// made in both places deliberately.
fn default_limits() -> Value {
    json!({
        "Periods": [{
            "Unit": "DAYS",
            "Value": 1,
            "MaxInvocationsPerProfile": 10,
            "Unlimited": false,
        }],
    })
}

/// RULE: a trigger's invocation limits are held in its record and reported, member for member,
/// by the create that stored them and by every later read — the policy the request stated,
/// with each of the structure's own unstated optional members absent, or the service's default
/// policy for a create that stated none.
///
/// The rows span what the rule generalises over: which of the structure's members the request
/// carries (`Periods` alone, `EventExpiration` alone, both, neither), which of a period's own
/// optional members it carries (`MaxInvocationsPerProfile`, and `Unlimited` both stated and
/// left to the model's own default of false), and how many periods the list holds — one and
/// the modelled maximum of four (`EventTriggerLimits$Periods` is `@length(min: 1, max: 4)`).
#[tokio::test]
async fn event_trigger_limits_are_reported_exactly_as_the_create_stored_them() {
    let emulator = Emulator::new();
    emulator.create_domain("limitsdom", 90).await;
    put_object_type(
        &emulator,
        "limitsdom",
        "Order_Record",
        json!({ "Description": "a type an event trigger watches" }),
    )
    .await;

    // (case, EventTriggerName, the EventTriggerLimits the request carries, the structure the
    // response must report — the same one, with every period's `Unlimited` as the model's own
    // default where the request left it unstated)
    let rows: Vec<(&str, &str, Option<Value>, Value)> = vec![
        (
            "periods alone, with the default Unlimited left unstated",
            "Periods_Only",
            Some(json!({
                "Periods": [{ "Unit": "DAYS", "Value": 1, "MaxInvocationsPerProfile": 10 }],
            })),
            json!({
                "Periods": [{
                    "Unit": "DAYS",
                    "Value": 1,
                    "MaxInvocationsPerProfile": 10,
                    "Unlimited": false,
                }],
            }),
        ),
        (
            "the expiration alone",
            "Expiration_Only",
            Some(json!({ "EventExpiration": 3_600_000 })),
            json!({ "EventExpiration": 3_600_000 }),
        ),
        (
            "an unlimited period carrying no maximum",
            "Unlimited_Period",
            Some(json!({ "Periods": [{ "Unit": "HOURS", "Value": 2, "Unlimited": true }] })),
            json!({ "Periods": [{ "Unit": "HOURS", "Value": 2, "Unlimited": true }] }),
        ),
        (
            "the expiration and the modelled maximum of four periods",
            "Four_Periods",
            Some(json!({
                "EventExpiration": 60_000,
                "Periods": [
                    { "Unit": "MINUTES", "Value": 30, "MaxInvocationsPerProfile": 2 },
                    { "Unit": "HOURS", "Value": 1, "Unlimited": false },
                    { "Unit": "DAYS", "Value": 7, "Unlimited": true },
                    { "Unit": "WEEKS", "Value": 4, "MaxInvocationsPerProfile": 1000 },
                ],
            })),
            json!({
                "EventExpiration": 60_000,
                "Periods": [
                    {
                        "Unit": "MINUTES",
                        "Value": 30,
                        "MaxInvocationsPerProfile": 2,
                        "Unlimited": false,
                    },
                    { "Unit": "HOURS", "Value": 1, "Unlimited": false },
                    { "Unit": "DAYS", "Value": 7, "Unlimited": true },
                    {
                        "Unit": "WEEKS",
                        "Value": 4,
                        "MaxInvocationsPerProfile": 1000,
                        "Unlimited": false,
                    },
                ],
            }),
        ),
        (
            "no limits at all, so the service's own policy",
            "No_Limits",
            None,
            default_limits(),
        ),
        (
            "a period at the lowest values the model admits",
            "Smallest_Period",
            Some(json!({
                "Periods": [{ "Unit": "MONTHS", "Value": 1, "MaxInvocationsPerProfile": 1 }],
            })),
            json!({
                "Periods": [{
                    "Unit": "MONTHS",
                    "Value": 1,
                    "MaxInvocationsPerProfile": 1,
                    "Unlimited": false,
                }],
            }),
        ),
        (
            "a period at the highest values the model admits",
            "Largest_Period",
            Some(json!({
                "Periods": [{ "Unit": "MINUTES", "Value": 60, "MaxInvocationsPerProfile": 1000 }],
            })),
            json!({
                "Periods": [{
                    "Unit": "MINUTES",
                    "Value": 60,
                    "MaxInvocationsPerProfile": 1000,
                    "Unlimited": false,
                }],
            }),
        ),
    ];

    for (case, name, limits, expected) in &rows {
        let mut request = json!({
            "ObjectTypeName": "Order_Record",
            "EventTriggerConditions": [trigger_condition()],
        });
        if let Some(limits) = limits {
            request["EventTriggerLimits"] = limits.clone();
        }

        let (status, created) = create_trigger(&emulator, "limitsdom", name, request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateEventTrigger 200, got {status} {created:?}"
        );
        assert_eq!(
            created.get("EventTriggerLimits"),
            Some(expected),
            "case {case:?}: expected the create to report EventTriggerLimits {expected:?}, \
             got {:?}",
            created.get("EventTriggerLimits")
        );

        // The limits are held in state, not merely echoed: the read of the trigger reports
        // the same structure.
        let (status, read) = emulator
            .send("GET", &format!("/domains/limitsdom/event-triggers/{name}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetEventTrigger 200, got {status} {read:?}"
        );
        assert_eq!(
            read.get("EventTriggerLimits"),
            Some(expected),
            "case {case:?}: expected the read to report EventTriggerLimits {expected:?}, \
             got {:?}",
            read.get("EventTriggerLimits")
        );
    }
}

/// RULE: a nested `Profile` reports the attribute map the profile was WRITTEN with — no
/// member at all for a profile no write ever handed one, and the map a write did hand it, the
/// empty one included — so `GetSegmentMembership` serves the same projection the other
/// profile readers do.
///
/// The rows span what the rule generalises over: what the create carried for `Attributes`
/// (nothing, an explicitly empty map, one entry, several) and whether the profile belongs to
/// the segment, since a member and a non-member are both answered with the profile beside the
/// result.
#[tokio::test]
async fn segment_membership_reports_the_attribute_map_the_profile_was_written_with() {
    let emulator = Emulator::new();
    emulator.create_domain("membershipattrs", 90).await;
    create_definition(
        &emulator,
        "membershipattrs",
        "Lovelaces",
        json!({
            "DisplayName": "Everyone named Lovelace",
            "SegmentGroups": criteria_on_last_name("Lovelace"),
        }),
    )
    .await;

    // (case, the profile the create carries, the Attributes the membership answer must
    // report)
    let rows: Vec<(&str, Value, Option<Value>)> = vec![
        (
            "a member profile created with no Attributes member",
            json!({ "LastName": "Lovelace", "FirstName": "Ada" }),
            None,
        ),
        (
            "a non-member profile created with no Attributes member",
            json!({ "LastName": "Hopper", "FirstName": "Grace" }),
            None,
        ),
        (
            "a member profile created with an explicitly empty map",
            json!({ "LastName": "Lovelace", "FirstName": "Anne", "Attributes": {} }),
            Some(json!({})),
        ),
        (
            "a member profile created with one attribute",
            json!({ "LastName": "Lovelace", "Attributes": { "tier": "gold" } }),
            Some(json!({ "tier": "gold" })),
        ),
        (
            "a non-member profile created with several attributes",
            json!({
                "LastName": "Babbage",
                "Attributes": { "tier": "silver", "segment": "eu" },
            }),
            Some(json!({ "tier": "silver", "segment": "eu" })),
        ),
    ];

    for (case, profile, expected) in &rows {
        let profile_id = emulator
            .create_profile("membershipattrs", profile.clone())
            .await;

        let (status, body) = emulator
            .post(
                "/domains/membershipattrs/segments/Lovelaces/membership",
                json!({ "ProfileIds": [&profile_id] }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetSegmentMembership 200, got {status} {body:?}"
        );
        let reported = body
            .get("Profiles")
            .and_then(Value::as_array)
            .and_then(|profiles| profiles.first())
            .unwrap_or_else(|| panic!("case {case:?}: no profile in {body:?}"))
            .get("Profile")
            .unwrap_or_else(|| panic!("case {case:?}: no nested Profile in {body:?}"));
        assert_eq!(
            reported.get("Attributes"),
            expected.as_ref(),
            "case {case:?}: expected Attributes {expected:?}, got {:?}",
            reported.get("Attributes")
        );
    }
}
