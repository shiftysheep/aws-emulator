// SPDX-License-Identifier: CC0-1.0

//! The statements this module makes that only the MODEL can settle, held to it.
//!
//! Three facts about a record of this service are written here as lists and constants — which
//! operations a record reports as read-only, which members its records withhold the value of,
//! and which refusals carry the caller no sentence at all — and each is a reading of this
//! service's own Smithy model. Nothing about a request or a response says whether a call
//! changed anything, whether a value is secret, or whether a fault shape declares prose, so
//! none of the three can be checked by calling the service: the only way they can be wrong is
//! by disagreeing with the model, and the only way to catch that is to read the model.
//!
//! So these tests take the model as the source and the module as the claim, over the WHOLE
//! surface rather than the operations an issue happened to name. An operation added to the
//! model and not to [`super::records_read_only`], a `@sensitive` member added and not to
//! [`super::SENSITIVE_MEMBERS`], and an error shape whose prose member comes or goes each
//! fail here — instead of silently recording a mutation as a read, writing a secret into event
//! history, or stating a sentence the caller never read.
//!
//! What a served call's record actually carries is the sibling module's own suite, over this
//! service's wire.

use super::*;

/// This service's Smithy model, as it ships beside this crate. Read at test time rather than
/// embedded: it is megabytes of JSON that no non-test build needs.
const MODEL_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-paymentcryptography-paymentcryptographycontrolplane.json"
);

/// The trait the model marks an operation that only REPORTS state with.
const READONLY_TRAIT: &str = "smithy.api#readonly";

/// The trait the model marks a shape whose values are secret with.
const SENSITIVE_TRAIT: &str = "smithy.api#sensitive";

/// The trait the model marks an error shape with.
const ERROR_TRAIT: &str = "smithy.api#error";

/// The member an error shape of this model declares for its prose.
const PROSE_MEMBER: &str = "Message";

/// The number of operations this service binds
/// (`smithy_query(query="digest")` -> `operation_count: 32`), so a model that grew or shrank
/// fails the tests below rather than letting them hold over fewer shapes than they claim.
const OPERATIONS: usize = 32;

/// This service's model as a document.
fn model() -> serde_json::Value {
    let model = std::fs::read_to_string(MODEL_PATH)
        .expect("the model that generated this crate ships beside it");
    serde_json::from_str(&model).expect("the model that generated this crate is JSON")
}

/// Every shape the model declares, keyed by its shape id.
fn shapes(model: &serde_json::Value) -> &serde_json::Map<String, serde_json::Value> {
    model["shapes"]
        .as_object()
        .expect("a Smithy model declares shapes")
}

/// RULE held to the model over the WHOLE surface: a call of this service is recorded as
/// having only REPORTED state exactly when the model marks its operation `@readonly`.
///
/// The names come from the model rather than from a second hand-written list, so an operation
/// whose trait says one thing and this recorder another fails here — the one way the two
/// could drift, since neither the request nor the response says whether a call changed
/// anything.
#[test]
fn the_recorded_read_only_flag_is_the_models_own_trait() {
    let model = model();
    let mut operations = 0;
    for (id, shape) in shapes(&model) {
        if shape["type"] != "operation" {
            continue;
        }
        operations += 1;
        let operation = id.rsplit('#').next().unwrap_or(id);
        let modelled = shape["traits"].get(READONLY_TRAIT).is_some();
        assert_eq!(
            records_read_only(operation),
            modelled,
            "case {operation}: expected readOnly {modelled} from the model's own \
             {READONLY_TRAIT} trait, got {}",
            records_read_only(operation)
        );
    }
    assert_eq!(
        operations, OPERATIONS,
        "case the model's surface: expected this service's {OPERATIONS} operations, got \
         {operations}"
    );
}

/// RULE held to the model: a record of this service withholds the value of exactly the
/// members this model marks `@sensitive` — either by carrying the redaction literal in their
/// place ([`super::SENSITIVE_MEMBERS`]) or, for the one member name this model also spells
/// for a value the serving API does disclose, by withholding it where it is ANSWERED
/// ([`super::EXPORTED_KEY_MATERIAL_POINTER`]).
///
/// The names come from the model, so a `@sensitive` member added later fails here instead of
/// reaching event history in the clear.
#[test]
fn every_sensitive_member_of_the_model_is_withheld_from_a_record() {
    let model = model();
    let shapes = shapes(&model);
    let sensitive: Vec<&String> = shapes
        .iter()
        .filter(|(_, shape)| shape["traits"].get(SENSITIVE_TRAIT).is_some())
        .map(|(id, _)| id)
        .collect();
    assert!(
        !sensitive.is_empty(),
        "this model declares sensitive shapes; found none, so this test would hold nothing"
    );

    // The member the record withholds on the ANSWER alone, read off the pointer that does it
    // so the two cannot name different members: `/wrappedKey/keyMaterial` -> `keyMaterial`.
    let answered_member = EXPORTED_KEY_MATERIAL_POINTER
        .rsplit('/')
        .next()
        .expect("the answered-material pointer names a member");

    let mut checked = 0;
    for (id, shape) in shapes {
        let Some(members) = shape["members"].as_object() else {
            continue;
        };
        for (member, declaration) in members {
            let target = declaration["target"].as_str().unwrap_or_default();
            if !sensitive.iter().any(|shape_id| *shape_id == target) {
                continue;
            }
            checked += 1;
            let withheld = SENSITIVE_MEMBERS.contains(&member.as_str())
                || ::service_common::management_events::recorded_member_name(member)
                    == answered_member;
            assert!(
                withheld,
                "case {id}${member}: it targets the sensitive shape {target}, so a record must \
                 withhold its value; SENSITIVE_MEMBERS holds {SENSITIVE_MEMBERS:?} and the \
                 answered member is {answered_member:?}"
            );
        }
    }
    assert!(
        checked > 0,
        "case the model's sensitive members: expected members targeting {sensitive:?}, found \
         none"
    );
}

/// RULE held to the model: a refusal of this service is recorded with no `errorMessage`
/// exactly when the fault shape it was answered with declares no member for prose, because
/// such a refusal carried the caller no sentence to record.
///
/// The shapes come from the model, so an error shape that gains or loses its prose member
/// fails here instead of letting a record state a sentence the caller never read — or drop one
/// the caller did.
#[test]
fn the_fault_shapes_without_prose_are_the_models_own() {
    let model = model();
    let mut errors = 0;
    for (id, shape) in shapes(&model) {
        if shape["traits"].get(ERROR_TRAIT).is_none() {
            continue;
        }
        errors += 1;
        let shape_name = id.rsplit('#').next().unwrap_or(id);
        let declares_prose = shape["members"]
            .as_object()
            .is_some_and(|members| members.contains_key(PROSE_MEMBER));
        assert_eq!(
            FAULT_SHAPES_WITHOUT_PROSE.contains(&shape_name),
            !declares_prose,
            "case {shape_name}: the model {} a {PROSE_MEMBER} member, so a record of a \
             refusal answered with it {} carry a sentence; FAULT_SHAPES_WITHOUT_PROSE holds \
             {FAULT_SHAPES_WITHOUT_PROSE:?}",
            if declares_prose {
                "declares"
            } else {
                "declares no"
            },
            if declares_prose { "does" } else { "does not" }
        );
    }
    assert!(
        errors > 0,
        "this model declares error shapes; found none, so this test would hold nothing"
    );
}

/// RULE held to the model: the `eventSource` every record of this service carries is this
/// service's own ARN namespace in CloudTrail's `<namespace>.amazonaws.com` form — not its
/// `endpointPrefix`, which names the host this endpoint answers on rather than the service a
/// lookup filters an event by.
#[test]
fn the_event_source_is_the_models_own_arn_namespace() {
    let model = model();
    let service = shapes(&model)
        .iter()
        .find(|(_, shape)| shape["type"] == "service")
        .map(|(_, shape)| shape.clone())
        .expect("a Smithy model declares its service shape");
    let namespace = service["traits"]["aws.api#service"]["arnNamespace"]
        .as_str()
        .expect("this service declares an ARN namespace");
    assert_eq!(
        EVENT_SOURCE,
        format!("{namespace}.amazonaws.com"),
        "case the event source: expected the model's own ARN namespace {namespace:?} in \
         CloudTrail's form, got {EVENT_SOURCE:?}"
    );
    // And the reading it is NOT: the endpoint prefix, which this model spells differently.
    let endpoint_prefix = service["traits"]["aws.api#service"]["endpointPrefix"]
        .as_str()
        .expect("this service declares an endpoint prefix");
    assert_ne!(
        EVENT_SOURCE,
        format!("{endpoint_prefix}.amazonaws.com"),
        "case the endpoint prefix: a record names the SERVICE, not the host it answers on"
    );
}
