// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the event-trigger surface of a domain: `CreateEventTrigger` and
//! the reader, the edit and the delete that serve what it stored (`GetEventTrigger`,
//! `UpdateEventTrigger`, `DeleteEventTrigger`).
//!
//! The rule under test: an event trigger is a resource of its domain, identified by the
//! (domain, `EventTriggerName`) pair, and it watches ONE of that domain's profile object
//! types. A create persists the object type, conditions, filters, limits and tags the
//! request states and answers from the record it stored; the reader serves that same record
//! and changes nothing; an edit replaces the members it states and leaves the rest, moving
//! only `LastUpdatedAt`; a delete removes the trigger and nothing else. A write naming an
//! object type the domain has not defined, and any call naming a domain or a trigger that is
//! not stored, is `ResourceNotFoundException` (404); a create of a name the domain already
//! holds is `BadRequestException` (400) with the stored trigger untouched.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::DELETE_ACKNOWLEDGEMENT;

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};
use crate::profile_objects::put_object_type;

/// `CreateEventTrigger` over the wire:
/// `POST /domains/{DomainName}/event-triggers/{EventTriggerName}`.
async fn create(emulator: &Emulator, domain: &str, name: &str, body: Value) -> (u16, Value) {
    emulator
        .post(&format!("/domains/{domain}/event-triggers/{name}"), body)
        .await
}

/// `GetEventTrigger` over the wire:
/// `GET /domains/{DomainName}/event-triggers/{EventTriggerName}`.
async fn get(emulator: &Emulator, domain: &str, name: &str) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/event-triggers/{name}"),
            None,
        )
        .await
}

/// `UpdateEventTrigger` over the wire:
/// `PUT /domains/{DomainName}/event-triggers/{EventTriggerName}`.
async fn update(emulator: &Emulator, domain: &str, name: &str, body: Value) -> (u16, Value) {
    emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/event-triggers/{name}"),
            Some(body),
        )
        .await
}

/// `DeleteEventTrigger` over the wire:
/// `DELETE /domains/{DomainName}/event-triggers/{EventTriggerName}`.
async fn delete(emulator: &Emulator, domain: &str, name: &str) -> (u16, Value) {
    emulator
        .send(
            "DELETE",
            &format!("/domains/{domain}/event-triggers/{name}"),
            None,
        )
        .await
}

/// Seed `domain` with the profile object type `name`, which an event trigger of that domain
/// can then watch.
async fn seed_object_type(emulator: &Emulator, domain: &str, name: &str) {
    put_object_type(
        emulator,
        domain,
        name,
        json!({ "Description": "a type an event trigger watches" }),
    )
    .await;
}

/// One `EventTriggerConditions` entry: a dimension comparing `field_name` against `values`
/// with `comparison_operator`, combined by `logical_operator`. The enum values are the
/// model's own (`smithy_query(query="shape",
/// shape="EventTriggerLogicalOperator,ComparisonOperator")`).
fn condition(
    logical_operator: &str,
    field_name: &str,
    comparison_operator: &str,
    values: &[&str],
) -> Value {
    json!({
        "EventTriggerDimensions": [{
            "ObjectAttributes": [{
                "Source": "source",
                "FieldName": field_name,
                "ComparisonOperator": comparison_operator,
                "Values": values,
            }],
        }],
        "LogicalOperator": logical_operator,
    })
}

/// The invocation limits a trigger created without any of its own is held under: ten
/// destination invocations per profile per day, with no ingestion-latency bound. Written out
/// here rather than taken from the crate's own constant, so a change to the policy has to be
/// made in both places deliberately.
fn default_event_trigger_limits() -> Value {
    json!({
        "Periods": [{
            "Unit": "DAYS",
            "Value": 1,
            "MaxInvocationsPerProfile": 10,
            "Unlimited": false,
        }],
    })
}

/// The members a trigger's create, read and edit all report, so one projection can be
/// compared across them.
const REPORTED_MEMBERS: [&str; 8] = [
    "EventTriggerName",
    "ObjectTypeName",
    "Description",
    "EventTriggerConditions",
    "SegmentFilter",
    "IntentFilterDefinition",
    "EventTriggerLimits",
    "Tags",
];

/// Assert that `read` reports exactly the members `written` reported, naming the case.
fn assert_same_projection(case: &str, written: &Value, read: &Value) {
    for member in REPORTED_MEMBERS {
        assert_eq!(
            read.get(member),
            written.get(member),
            "case {case:?}: expected the read's {member} to be the write's ({:?}), got {:?}",
            written.get(member),
            read.get(member)
        );
    }
    assert_eq!(
        read.get("CreatedAt"),
        written.get("CreatedAt"),
        "case {case:?}: expected the read's CreatedAt to be the write's ({:?}), got {:?}",
        written.get("CreatedAt"),
        read.get("CreatedAt")
    );
}

/// RULE: a create persists the object type, conditions, filters, limits and tags the request
/// states and answers from the record it stored, so the reader reports the same trigger and
/// reading it changes nothing.
#[tokio::test]
async fn a_created_event_trigger_reads_back_as_it_was_stored() {
    let emulator = Emulator::new();
    emulator.create_domain("trigdom", 90).await;
    seed_object_type(&emulator, "trigdom", "Contact_Record").await;
    seed_object_type(&emulator, "trigdom", "_Order-Type9").await;

    // The longest `EventTriggerName` the model admits: its `@length(max: 64)`.
    let longest_name = "T".repeat(64);

    // The rows differ along what the rule generalises over: which optional members the
    // request carries, how many conditions and dimensions it carries, which object type the
    // trigger watches, and the shape of the trigger's own name.
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "only the members a create requires",
            "OrderPlaced",
            json!({
                "ObjectTypeName": "Contact_Record",
                "EventTriggerConditions": [condition("ANY", "Amount", "GREATER_THAN", &["100"])],
            }),
        ),
        (
            "every optional member, and a leading-underscore object type",
            "order-placed_2",
            json!({
                "ObjectTypeName": "_Order-Type9",
                "Description": "fires on a large order",
                "EventTriggerConditions": [
                    condition("ALL", "Amount", "GREATER_THAN_OR_EQUAL", &["100"]),
                    condition("NONE", "Channel", "INCLUSIVE", &["web", "app"]),
                ],
                "SegmentFilter": "high-value",
                "EventTriggerLimits": {
                    "EventExpiration": 3_600_000,
                    "Periods": [
                        // `Unlimited` carries the model's own default of false, so it is
                        // stated here as the response reports it.
                        {
                            "Unit": "HOURS",
                            "Value": 1,
                            "MaxInvocationsPerProfile": 5,
                            "Unlimited": false,
                        },
                        { "Unit": "DAYS", "Value": 7, "Unlimited": true },
                    ],
                },
                "Tags": { "team": "crm", "cost-center": "42" },
            }),
        ),
        (
            "the maximum number of conditions the model admits",
            &longest_name,
            json!({
                "ObjectTypeName": "Contact_Record",
                "EventTriggerConditions": [
                    condition("ANY", "A", "EQUAL", &["1"]),
                    condition("ALL", "B", "CONTAINS", &["2"]),
                    condition("NONE", "C", "BEGINS_WITH", &["3"]),
                    condition("ANY", "D", "ENDS_WITH", &["4"]),
                    condition("ALL", "E", "LESS_THAN", &["5"]),
                ],
            }),
        ),
        (
            "an intent filter definition",
            "IntentFiltered",
            json!({
                "ObjectTypeName": "Contact_Record",
                "EventTriggerConditions": [condition("ANY", "Amount", "BETWEEN", &["1", "9"])],
                "IntentFilterDefinition": {
                    "Groups": [{
                        "Conditions": [{
                            "Intent": { "IntentDomain": "DEFAULT", "Type": "PRICE_SENSITIVITY" },
                            "ComparisonOperator": "INCLUSIVE",
                            "Values": ["HIGH"],
                        }],
                        "LogicalOperator": "ANY",
                    }],
                    "LogicalOperator": "ALL",
                },
            }),
        ),
    ];

    for (case, name, request) in &rows {
        let (status, created) = create(&emulator, "trigdom", name, request.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateEventTrigger 200, got {status} {created:?}"
        );

        // The create answers from the record it stored: every member the request stated,
        // reported back under its own name.
        for member in [
            "ObjectTypeName",
            "Description",
            "EventTriggerConditions",
            "SegmentFilter",
            "IntentFilterDefinition",
        ] {
            assert_eq!(
                created.get(member),
                request.get(member),
                "case {case:?}: expected {member} = {:?}, got {:?}",
                request.get(member),
                created.get(member)
            );
        }
        // `EventTriggerLimits` is reported either way: the policy the request stated, or the
        // service's own default for a create that stated none.
        let expected_limits = request
            .get("EventTriggerLimits")
            .cloned()
            .unwrap_or_else(default_event_trigger_limits);
        assert_eq!(
            created.get("EventTriggerLimits"),
            Some(&expected_limits),
            "case {case:?}: expected EventTriggerLimits {expected_limits:?}, got {:?}",
            created.get("EventTriggerLimits")
        );
        assert_eq!(
            created.get("EventTriggerName").and_then(Value::as_str),
            Some(*name),
            "case {case:?}: expected the name the trigger was addressed by, got {:?}",
            created.get("EventTriggerName")
        );
        // `Tags` is reported either way: the map the request carried, or an empty map for a
        // create that carried none.
        let expected_tags = request.get("Tags").cloned().unwrap_or_else(|| json!({}));
        assert_eq!(
            created.get("Tags"),
            Some(&expected_tags),
            "case {case:?}: expected Tags {expected_tags:?}, got {:?}",
            created.get("Tags")
        );
        for member in ["CreatedAt", "LastUpdatedAt"] {
            let stamp = created.get(member).cloned().unwrap_or(Value::Null);
            assert!(
                stamp.is_number(),
                "case {case:?}: expected a {member} timestamp, got {stamp:?}"
            );
        }

        // The reader serves that same record.
        let (status, read) = get(&emulator, "trigdom", name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetEventTrigger 200, got {status} {read:?}"
        );
        assert_same_projection(case, &created, &read);

        // A read reports, so a second one answers exactly the same.
        let (status, again) = get(&emulator, "trigdom", name).await;
        assert_eq!(
            (status, &again),
            (200, &read),
            "case {case:?}: a read must not change what a later caller sees"
        );
    }
}

/// RULE: a trigger watches one of its domain's profile object types, so a create or an edit
/// naming an object type the domain has not defined is refused
/// `ResourceNotFoundException` (404) and nothing is written.
#[tokio::test]
async fn an_event_trigger_write_requires_an_object_type_the_domain_defines() {
    let emulator = Emulator::new();
    emulator.create_domain("objdom", 90).await;
    seed_object_type(&emulator, "objdom", "Contact_Record").await;
    // A type that existed and was removed: a name the domain no longer defines.
    seed_object_type(&emulator, "objdom", "Removed_Type").await;
    let (status, body) = emulator
        .send("DELETE", "/domains/objdom/object-types/Removed_Type", None)
        .await;
    assert_eq!(
        status, 200,
        "seeding: expected DeleteProfileObjectType 200, got {status} {body:?}"
    );

    let conditions = json!([condition("ANY", "Amount", "GREATER_THAN", &["1"])]);

    // The stored trigger an edit is attempted against, so a refused edit can be shown to
    // have changed nothing.
    let stored = json!({
        "ObjectTypeName": "Contact_Record",
        "EventTriggerConditions": conditions,
    });
    let (status, created) = create(&emulator, "objdom", "Stored", stored.clone()).await;
    assert_eq!(
        status, 200,
        "seeding: expected CreateEventTrigger 200, got {status} {created:?}"
    );

    // The rows are the ways a name names no object type of the domain: never defined, a
    // case that differs from the defined one, and one a delete removed. The charset of
    // `typeName` is `^[a-zA-Z_][a-zA-Z_0-9-]*$`, so each is a name the boundary admits.
    let undefined = [
        ("a type that was never defined", "Nowhere_Type"),
        ("a type whose name differs in case", "contact_record"),
        ("a type a delete removed", "Removed_Type"),
    ];

    for (case, object_type) in undefined {
        let expected = format!("Object type with name {object_type} not found");

        let (status, refused) = create(
            &emulator,
            "objdom",
            "Rejected",
            json!({
                "ObjectTypeName": object_type,
                "EventTriggerConditions": conditions,
            }),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected CreateEventTrigger 404, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException from the create, got {refused:?}"
        );
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case:?}: expected {expected:?} from the create, got {:?}",
            error_message(&refused)
        );

        // The refused create persisted nothing.
        let (status, read) = get(&emulator, "objdom", "Rejected").await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the refused create to persist nothing, got {status} {read:?}"
        );

        let (status, refused) =
            update(&emulator, "objdom", "Stored", json!({ "ObjectTypeName": object_type })).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected UpdateEventTrigger 404, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException from the edit, got {refused:?}"
        );
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case:?}: expected {expected:?} from the edit, got {:?}",
            error_message(&refused)
        );

        // The refused edit left the stored trigger as the create stored it.
        let (status, read) = get(&emulator, "objdom", "Stored").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the stored trigger still readable, got {status} {read:?}"
        );
        assert_same_projection(case, &created, &read);
    }
}

/// RULE: an edit replaces the members it states, leaves the ones it omits where the create
/// put them, keeps `CreatedAt` and moves `LastUpdatedAt` forward, and the reader serves the
/// record the edit left behind.
#[tokio::test]
async fn an_edit_replaces_the_members_it_states_and_leaves_the_rest() {
    let emulator = Emulator::new();
    emulator.create_domain("editdom", 90).await;
    seed_object_type(&emulator, "editdom", "Contact_Record").await;
    seed_object_type(&emulator, "editdom", "Order_Record").await;

    let (status, created) = create(
        &emulator,
        "editdom",
        "Edited",
        json!({
            "ObjectTypeName": "Contact_Record",
            "Description": "the created description",
            "EventTriggerConditions": [condition("ANY", "Amount", "GREATER_THAN", &["10"])],
            "SegmentFilter": "created-segment",
            "Tags": { "team": "crm" },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "seeding: expected CreateEventTrigger 200, got {status} {created:?}"
    );

    // The rows differ along WHICH member the edit states, so each shows both halves of the
    // rule: the stated member replaced, every other one left alone.
    let rows: Vec<(&str, Value)> = vec![
        (
            "the description alone",
            json!({ "Description": "an edited description" }),
        ),
        (
            "the object type alone",
            json!({ "ObjectTypeName": "Order_Record" }),
        ),
        (
            "the conditions alone",
            json!({
                "EventTriggerConditions": [condition("ALL", "Channel", "INCLUSIVE", &["web"])],
            }),
        ),
        (
            "the segment filter alone",
            json!({ "SegmentFilter": "edited-segment" }),
        ),
        (
            "the limits alone",
            json!({
                "EventTriggerLimits": {
                    "EventExpiration": 60_000,
                    "Periods": [{
                        "Unit": "MINUTES",
                        "Value": 30,
                        "MaxInvocationsPerProfile": 2,
                        "Unlimited": false,
                    }],
                },
            }),
        ),
        (
            "every editable member at once",
            json!({
                "ObjectTypeName": "Contact_Record",
                "Description": "the last description",
                "EventTriggerConditions": [condition("NONE", "Amount", "LESS_THAN", &["3"])],
                "SegmentFilter": "last-segment",
                "EventTriggerLimits": { "EventExpiration": 120_000 },
            }),
        ),
    ];

    // What the trigger reports before each edit: the previous answer, so an omitted member
    // is asserted to be the value the trigger already held.
    let mut held = created.clone();
    for (case, request) in &rows {
        let (status, edited) = update(&emulator, "editdom", "Edited", request.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateEventTrigger 200, got {status} {edited:?}"
        );

        for member in [
            "ObjectTypeName",
            "Description",
            "EventTriggerConditions",
            "SegmentFilter",
            "EventTriggerLimits",
        ] {
            let expected = request.get(member).or_else(|| held.get(member));
            assert_eq!(
                edited.get(member),
                expected,
                "case {case:?}: expected {member} = {expected:?}, got {:?}",
                edited.get(member)
            );
        }
        // Tags are not editable through this operation, so they stay as the create stored
        // them.
        assert_eq!(
            edited.get("Tags"),
            created.get("Tags"),
            "case {case:?}: expected the created Tags ({:?}), got {:?}",
            created.get("Tags"),
            edited.get("Tags")
        );
        // The create's instant is a property of the create, so an edit leaves it; the edit
        // instant never goes backwards.
        assert_eq!(
            edited.get("CreatedAt"),
            created.get("CreatedAt"),
            "case {case:?}: expected CreatedAt to stay {:?}, got {:?}",
            created.get("CreatedAt"),
            edited.get("CreatedAt")
        );
        let previous = held.get("LastUpdatedAt").and_then(Value::as_i64);
        let now = edited.get("LastUpdatedAt").and_then(Value::as_i64);
        assert!(
            now.is_some() && now > previous,
            "case {case:?}: expected LastUpdatedAt past {previous:?}, got {now:?}"
        );

        // The reader serves the record the edit left behind.
        let (status, read) = get(&emulator, "editdom", "Edited").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetEventTrigger 200, got {status} {read:?}"
        );
        assert_same_projection(case, &edited, &read);

        held = edited;
    }
}

/// RULE: the (domain, name) pair identifies one trigger, so a create of a name the domain
/// already holds is refused `BadRequestException` (400) and leaves the stored trigger
/// untouched, while the same name in another domain is a different trigger.
#[tokio::test]
async fn an_event_trigger_name_identifies_one_trigger_in_its_domain() {
    let emulator = Emulator::new();
    for domain in ["onedom", "otherdom"] {
        emulator.create_domain(domain, 90).await;
        seed_object_type(&emulator, domain, "Contact_Record").await;
    }

    let rows: Vec<(&str, &str, Value, Value)> = vec![
        (
            "a loser naming other conditions",
            "Shared_Name",
            json!({
                "ObjectTypeName": "Contact_Record",
                "EventTriggerConditions": [condition("ANY", "Amount", "GREATER_THAN", &["1"])],
                "Tags": { "team": "crm" },
            }),
            json!({
                "ObjectTypeName": "Contact_Record",
                "EventTriggerConditions": [condition("ALL", "Channel", "INCLUSIVE", &["web"])],
            }),
        ),
        (
            "a loser naming the same conditions",
            "Another-Shared",
            json!({
                "ObjectTypeName": "Contact_Record",
                "EventTriggerConditions": [condition("NONE", "Amount", "LESS_THAN", &["9"])],
            }),
            json!({
                "ObjectTypeName": "Contact_Record",
                "EventTriggerConditions": [condition("NONE", "Amount", "LESS_THAN", &["9"])],
                "Description": "the loser's description",
            }),
        ),
    ];

    for (case, name, winner, loser) in &rows {
        let (status, created) = create(&emulator, "onedom", name, winner.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the first create to win, got {status} {created:?}"
        );

        let (status, refused) = create(&emulator, "onedom", name, loser.clone()).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a name the domain holds, got {status} \
             {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {refused:?}"
        );
        let expected = format!("Event trigger with name {name} already exists");
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case:?}: expected the already-exists sentence {expected:?}, got {:?}",
            error_message(&refused)
        );

        // The refused create changed nothing.
        let (status, read) = get(&emulator, "onedom", name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the winner still readable, got {status} {read:?}"
        );
        assert_same_projection(case, &created, &read);

        // The identity is the PAIR, so the same name in another domain is a trigger of its
        // own.
        let (status, elsewhere) = create(&emulator, "otherdom", name, loser.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected another domain's trigger of the same name to be created, \
             got {status} {elsewhere:?}"
        );
        assert_eq!(
            elsewhere.get("EventTriggerConditions"),
            loser.get("EventTriggerConditions"),
            "case {case:?}: expected the other domain's trigger to hold its own conditions, got \
             {:?}",
            elsewhere.get("EventTriggerConditions")
        );
    }
}

/// RULE: a delete removes the trigger it names and nothing else, acknowledging with this
/// service's one fixed delete message, so the reader no longer serves it while every other
/// trigger of the domain still reads back, and a second delete of the same name has nothing
/// left to remove. Every operation still addressing the removed trigger is refused as the
/// missing resource it now is, each wording that absence in its OWN fixed text: the read and
/// the delete spell the resource "Event trigger", the edit spells it "Event Trigger".
#[tokio::test]
async fn a_deleted_event_trigger_is_gone_and_its_siblings_remain() {
    let emulator = Emulator::new();
    emulator.create_domain("deldom", 90).await;
    seed_object_type(&emulator, "deldom", "Contact_Record").await;

    let names = ["first", "second", "third"];
    for name in names {
        let (status, body) = create(
            &emulator,
            "deldom",
            name,
            json!({
                "ObjectTypeName": "Contact_Record",
                "Description": format!("the {name} trigger"),
                "EventTriggerConditions": [condition("ANY", "Amount", "EQUAL", &[name])],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected CreateEventTrigger 200, got {status} {body:?}"
        );
    }

    let mut remaining: Vec<&str> = names.to_vec();
    for name in names {
        let (status, deleted) = delete(&emulator, "deldom", name).await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected DeleteEventTrigger 200, got {status} {deleted:?}"
        );
        assert_eq!(
            deleted.get("Message").and_then(Value::as_str),
            Some(DELETE_ACKNOWLEDGEMENT),
            "case {name:?}: expected the fixed delete acknowledgement, got {deleted:?}"
        );

        remaining.retain(|held| *held != name);

        // The trigger is gone from the reader, nothing is left to delete, and there is
        // nothing left to edit either — each of the three words that one absence in its own
        // fixed text, the edit spelling the resource "Event Trigger".
        let read_wording = format!("Event trigger with name {name} not found");
        let edit_wording = format!("Event Trigger with name {name} not found");
        for (operation, expected, (status, refused)) in [
            (
                "GetEventTrigger",
                read_wording.as_str(),
                get(&emulator, "deldom", name).await,
            ),
            (
                "DeleteEventTrigger",
                read_wording.as_str(),
                delete(&emulator, "deldom", name).await,
            ),
            (
                "UpdateEventTrigger",
                edit_wording.as_str(),
                update(
                    &emulator,
                    "deldom",
                    name,
                    json!({ "Description": "an edit of a deleted trigger" }),
                )
                .await,
            ),
        ] {
            assert_eq!(
                status, 404,
                "case {name:?}: expected {operation} 404 for a deleted trigger, got {status} \
                 {refused:?}"
            );
            assert_eq!(
                error_code(&refused),
                "ResourceNotFoundException",
                "case {name:?}: expected ResourceNotFoundException from {operation}, got \
                 {refused:?}"
            );
            assert_eq!(
                error_message(&refused),
                expected,
                "case {name:?}: expected {expected:?} from {operation}, got {:?}",
                error_message(&refused)
            );
        }

        // Every sibling still reads back, description and all.
        for held in &remaining {
            let (status, read) = get(&emulator, "deldom", held).await;
            assert_eq!(
                status, 200,
                "case {name:?}: expected the sibling {held:?} untouched, got {status} {read:?}"
            );
            let description = format!("the {held} trigger");
            assert_eq!(
                read.get("Description").and_then(Value::as_str),
                Some(description.as_str()),
                "case {name:?}: expected the sibling {held:?} to keep its description, got {:?}",
                read.get("Description")
            );
        }
    }
}

/// RULE: a reference to a resource that is not stored is `ResourceNotFoundException` (404),
/// worded for the resource that is missing — the domain, or the trigger in it.
#[tokio::test]
async fn an_absent_domain_or_event_trigger_is_not_found() {
    let emulator = Emulator::new();
    emulator.create_domain("here", 90).await;
    seed_object_type(&emulator, "here", "Contact_Record").await;

    let request = json!({
        "ObjectTypeName": "Contact_Record",
        "EventTriggerConditions": [condition("ANY", "Amount", "GREATER_THAN", &["1"])],
    });

    for (case, domain) in [
        ("a domain that was never created", "nowhere"),
        ("a domain whose name differs in case", "Here"),
    ] {
        for (operation, (status, refused)) in [
            (
                "CreateEventTrigger",
                create(&emulator, domain, "Any_Name", request.clone()).await,
            ),
            ("GetEventTrigger", get(&emulator, domain, "Any_Name").await),
            (
                "UpdateEventTrigger",
                update(&emulator, domain, "Any_Name", json!({})).await,
            ),
            (
                "DeleteEventTrigger",
                delete(&emulator, domain, "Any_Name").await,
            ),
        ] {
            assert_eq!(
                status, 404,
                "case {case:?}: expected {operation} 404, got {status} {refused:?}"
            );
            assert_eq!(
                error_code(&refused),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException from {operation}, got \
                 {refused:?}"
            );
            let expected = format!("Domain with name {domain} not found");
            assert_eq!(
                error_message(&refused),
                expected,
                "case {case:?}: expected {expected:?} from {operation}, got {:?}",
                error_message(&refused)
            );
        }
    }

    // The domain exists, the trigger does not: the refusal names the trigger.
    let (status, created) = create(&emulator, "here", "Stored", request.clone()).await;
    assert_eq!(
        status, 200,
        "case \"the stored trigger\": expected 200, got {status} {created:?}"
    );
    for (case, name) in [
        ("a trigger that was never created", "Absent"),
        ("a trigger whose name differs in case", "stored"),
    ] {
        // Each operation of this surface words the absent trigger in its OWN fixed text:
        // the read and the delete spell the resource "Event trigger", the edit spells it
        // "Event Trigger".
        for (operation, expected, (status, refused)) in [
            (
                "GetEventTrigger",
                format!("Event trigger with name {name} not found"),
                get(&emulator, "here", name).await,
            ),
            (
                "UpdateEventTrigger",
                format!("Event Trigger with name {name} not found"),
                update(&emulator, "here", name, json!({ "Description": "anything" })).await,
            ),
            (
                "DeleteEventTrigger",
                format!("Event trigger with name {name} not found"),
                delete(&emulator, "here", name).await,
            ),
        ] {
            assert_eq!(
                status, 404,
                "case {case:?}: expected {operation} 404, got {status} {refused:?}"
            );
            assert_eq!(
                error_code(&refused),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException from {operation}, got \
                 {refused:?}"
            );
            assert_eq!(
                error_message(&refused),
                expected,
                "case {case:?}: expected {expected:?} from {operation}, got {:?}",
                error_message(&refused)
            );
        }
    }
}
