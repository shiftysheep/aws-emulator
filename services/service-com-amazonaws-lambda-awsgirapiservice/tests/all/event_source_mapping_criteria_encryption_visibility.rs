// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH readers of an event source mapping report its filter criteria,
//! across the whole life of the customer managed key those criteria are sealed under.
//!
//! THE RULE: a mapping's criteria are sealed exactly while it holds a customer managed key for
//! them — "by default, Lambda does not encrypt your filter criteria object. Specify this property
//! to encrypt data using your own customer managed key" (`KMSKeyArn`) — and sealed criteria are
//! the one member the list form withholds: `FilterCriteria` "shows up as null in the response of
//! ListEventSourceMapping API calls ... You can view this field in plaintext in the response of
//! GetEventSourceMapping and DeleteEventSourceMapping calls if you have kms:Decrypt permissions
//! for the correct KMS key" (`smithy_query(query="doc",
//! shape="EventSourceMappingConfiguration", member="FilterCriteria")`). So `GetEventSourceMapping`
//! reports the stored criteria whatever key they are under, `ListEventSourceMappings` reports them
//! exactly when the mapping holds no such key, and the EMPTY value `KMSKeyArn`'s own pattern
//! admits (`^(arn:(aws[a-zA-Z-]*)?:[a-z0-9-.]+:.*)|()$`, `@length(min: 0)`) names no key, so an
//! update stating it stops the encryption and the list form starts reporting those same criteria —
//! whichever call set the key, and whichever call clears it, as often as a caller changes its mind.
//!
//! The lifecycle the same flow waits on rides along: every answer of a mapping whose `Enabled`
//! asks for no polling reports the terminal `Disabled` ("when false, Lambda pauses polling and
//! invocation"), there being no poller stood up for the clock to owe a move, so a client that
//! creates such a mapping and waits for it to settle before using it is not waiting for a
//! transition that never comes; a mapping that polls settles into `Enabled` instead.
//!
//! The rows differ along what the rule generalises over: WHICH call named the key (the create, a
//! later update), whether the mapping polls at all, which event source it maps (a queue, a shard
//! source, an MSK cluster), how many filters the criteria carry, and which published spelling of
//! this service's principal the key policy admits the decrypt to.
//!
//! Every row drives real HTTP requests through the production `MultiServiceRouter` with the key
//! service mounted beside Lambda on ONE engine, so each key is one this account really holds, and
//! reads every phase back through both `GetEventSourceMapping` and `ListEventSourceMappings`, so a
//! change that was answered but never stored fails here. Nothing waits for a span of wall clock:
//! the transitions a row owes are waited for by looking again until the mapping REPORTS them
//! ([`crate::event_source_mappings::await_mapping_state`]).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::durable_execution_completion::router_with_key_service;
use crate::event_source_filter_criteria_key_policy::{
    given_key, key_policy, regional_principal, regionless_principal, service_statement,
    DECRYPT_ACTION,
};
use crate::event_source_mappings::{
    accepted_update_state, await_mapping_state, call, create_function, create_mapping,
    create_request, created_state, get_mapping, list_mappings, settled_state, Answer, MAPPINGS_URI,
};

/// The Region every request below is addressed in, and the account this emulator answers for
/// (`engine::EMULATOR_ACCOUNT_ID`).
const REGION: &str = "us-east-1";
/// See [`REGION`].
const ACCOUNT: &str = "000000000000";

/// The other action Lambda performs under a mapping's key, sealing the criteria in the first
/// place — beside the decrypt that reads them back again
/// ([`crate::event_source_filter_criteria_key_policy::DECRYPT_ACTION`]).
const DATA_KEY_ACTION: &str = "kms:GenerateDataKey";

/// A key this account holds whose policy admits this service, named by `principal`, the two uses
/// Lambda makes of a mapping's filter-criteria key — written through the key-policy suite's own
/// builders, so there is ONE statement in this target of what such a document looks like.
async fn given_allowing_key(
    router: &MultiServiceRouter,
    case: &str,
    principal: &str,
) -> String {
    let policy = key_policy(vec![service_statement(
        "LetLambdaReadTheCriteria",
        "Allow",
        principal,
        &[DECRYPT_ACTION, DATA_KEY_ACTION],
        None,
    )]);
    given_key(router, case, Some(policy)).await
}

/// `UpdateEventSourceMapping` on the mapping `uuid` names
/// (`PUT /2015-03-31/event-source-mappings/{UUID}`).
async fn update_mapping(router: &MultiServiceRouter, uuid: &str, body: &Value) -> Answer {
    call(router, "PUT", &format!("{MAPPINGS_URI}/{uuid}"), body).await
}

/// The entry `ListEventSourceMappings` reports for the mapping `uuid` names, narrowed to its own
/// event source — a listing that does not report it at all is a failure of the row.
async fn listed_entry(
    router: &MultiServiceRouter,
    case: &str,
    phase: &str,
    event_source: &str,
    uuid: &str,
) -> Value {
    let listed = list_mappings(router, &format!("EventSourceArn={event_source}")).await;
    assert_eq!(
        listed.status,
        200,
        "case {case:?} ({phase}): the listing must answer 200, got {} {}",
        listed.status,
        listed.text()
    );
    listed
        .mappings()
        .into_iter()
        .find(|mapping| mapping.get("UUID").and_then(Value::as_str) == Some(uuid))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?} ({phase}): the listing must report the mapping {uuid}, got {}",
                listed.text()
            )
        })
}

/// Assert both readers report what the rule says of a mapping whose criteria ARE sealed: the get
/// reports them in plaintext beside the key, the listing withholds them and reports the key.
async fn assert_sealed(
    router: &MultiServiceRouter,
    case: &str,
    phase: &str,
    uuid: &str,
    event_source: &str,
    key_arn: &str,
    criteria: &Value,
) {
    let fetched = get_mapping(router, uuid).await;
    assert_eq!(
        (
            fetched.status,
            fetched.json().get("FilterCriteria").cloned(),
            fetched.json().get("KMSKeyArn").cloned()
        ),
        (
            200,
            Some(criteria.clone()),
            Some(Value::String(key_arn.to_string()))
        ),
        "case {case:?} ({phase}): the get must report the criteria under {key_arn}, got {} {}",
        fetched.status,
        fetched.text()
    );

    let entry = listed_entry(router, case, phase, event_source, uuid).await;
    assert_eq!(
        entry.get("FilterCriteria"),
        None,
        "case {case:?} ({phase}): the listing must withhold the sealed criteria, got {entry}"
    );
    assert_eq!(
        entry.get("KMSKeyArn"),
        Some(&Value::String(key_arn.to_string())),
        "case {case:?} ({phase}): the listing must still report the key, got {entry}"
    );
}

/// Assert both readers report what the rule says of a mapping holding NO key for its criteria:
/// each reports the criteria, and neither reports a key.
async fn assert_unsealed(
    router: &MultiServiceRouter,
    case: &str,
    phase: &str,
    uuid: &str,
    event_source: &str,
    criteria: &Value,
) {
    let fetched = get_mapping(router, uuid).await;
    assert_eq!(
        (
            fetched.status,
            fetched.json().get("FilterCriteria").cloned(),
            fetched.json().get("KMSKeyArn").cloned()
        ),
        (200, Some(criteria.clone()), None),
        "case {case:?} ({phase}): the get must report the criteria under no key, got {} {}",
        fetched.status,
        fetched.text()
    );

    let entry = listed_entry(router, case, phase, event_source, uuid).await;
    assert_eq!(
        entry.get("FilterCriteria"),
        Some(criteria),
        "case {case:?} ({phase}): the listing must report the unsealed criteria, got {entry}"
    );
    assert_eq!(
        entry.get("KMSKeyArn"),
        None,
        "case {case:?} ({phase}): the listing must report no key, got {entry}"
    );
}

/// One row: the mapping to create, the criteria it carries, and whether its create or a later
/// update is the call that names the key.
struct Row {
    case: &'static str,
    function: &'static str,
    event_source: String,
    /// What the create states beside the function, the source and the criteria.
    extras: Value,
    /// The criteria this mapping carries throughout.
    criteria: Value,
    /// Whether the CREATE names the key (otherwise a later update does).
    sealed_by_create: bool,
    /// Which published spelling of the service principal this row's key policy names.
    principal: String,
}

/// The rows.
fn rows() -> Vec<Row> {
    vec![
        // The recorded flow: a paused queue mapping whose criteria are sealed by its own create.
        Row {
            case: "a paused queue mapping sealed by its create",
            function: "criteria-key-paused-queue",
            event_source: format!("arn:aws:sqs:{REGION}:{ACCOUNT}:criteria-visibility-paused"),
            extras: json!({ "Enabled": false, "BatchSize": 1 }),
            criteria: json!({ "Filters": [{ "Pattern": "{\"body\":{\"tier\":[\"gold\"]}}" }] }),
            sealed_by_create: true,
            principal: regionless_principal(),
        },
        // A mapping that POLLS, sealed by a later update rather than by its create, and carrying
        // more than one filter — "a list of filters" (`FilterCriteria$Filters`).
        Row {
            case: "a polling queue mapping sealed by a later update",
            function: "criteria-key-polling-queue",
            event_source: format!("arn:aws:sqs:{REGION}:{ACCOUNT}:criteria-visibility-polling"),
            extras: json!({}),
            criteria: json!({
                "Filters": [
                    { "Pattern": "{\"body\":{\"tier\":[\"gold\"]}}" },
                    { "Pattern": "{\"body\":{\"tier\":[\"silver\"]}}" },
                ],
            }),
            sealed_by_create: false,
            principal: regional_principal(),
        },
        // A SHARD source, whose mapping reports its lifecycle and its criteria the same way.
        Row {
            case: "a paused dynamodb stream mapping sealed by its create",
            function: "criteria-key-paused-stream",
            event_source: format!(
                "arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/criteria-orders/stream/2026-10-23T11:46:49.000"
            ),
            extras: json!({ "Enabled": false, "StartingPosition": "LATEST" }),
            criteria: json!({ "Filters": [{ "Pattern": "{\"eventName\":[\"INSERT\"]}" }] }),
            sealed_by_create: true,
            principal: regionless_principal(),
        },
        // An MSK cluster, mapped with polling paused and sealed by a later update.
        Row {
            case: "a paused msk mapping sealed by a later update",
            function: "criteria-key-paused-cluster",
            event_source: format!(
                "arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/criteria-events/11111111-2222-3333-4444-555555555555-1"
            ),
            extras: json!({ "Enabled": false, "Topics": ["orders"] }),
            criteria: json!({ "Filters": [{ "Pattern": "{\"value\":{\"tier\":[\"gold\"]}}" }] }),
            sealed_by_create: false,
            principal: regionless_principal(),
        },
    ]
}

#[tokio::test]
async fn clearing_the_criteria_key_is_what_makes_the_listing_report_them_again() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_with_key_service(&engine);

    for row in rows() {
        let Row {
            case,
            function,
            event_source,
            extras,
            criteria,
            sealed_by_create,
            principal,
        } = row;
        create_function(&router, function).await;
        let key_arn = given_allowing_key(&router, case, &principal).await;

        // Whether this mapping polls is what the states below follow from, and it never changes
        // in this flow: only the key does.
        let polls = extras.get("Enabled").and_then(Value::as_bool) != Some(false);
        let settles_into = settled_state(&extras);

        let mut create_extras = extras.clone();
        let members = create_extras
            .as_object_mut()
            .expect("the row's extras are an object");
        members.insert("FilterCriteria".to_string(), criteria.clone());
        if sealed_by_create {
            members.insert("KMSKeyArn".to_string(), json!(key_arn));
        }
        let created = create_mapping(
            &router,
            &create_request(function, Some(&event_source), &create_extras),
        )
        .await;
        assert_eq!(
            (created.status, created.string("State").as_deref()),
            (202, Some(created_state(Some(&event_source), &extras))),
            "case {case:?}: the create must answer 202 in {}, got {} {}",
            created_state(Some(&event_source), &extras),
            created.status,
            created.text()
        );
        let uuid = created.string("UUID").unwrap_or_else(|| {
            panic!(
                "case {case:?}: the create must answer a UUID, got {}",
                created.text()
            )
        });
        // The settle is owed by the CLOCK, so this waits for the mapping to REPORT the state its
        // own polling setting asks for rather than for a span of its own.
        await_mapping_state(&router, case, &uuid, settles_into).await;

        if !sealed_by_create {
            // Before the key is named, the criteria are under none: both readers report them.
            assert_unsealed(
                &router,
                case,
                "before the key is named",
                &uuid,
                &event_source,
                &criteria,
            )
            .await;

            let sealed = update_mapping(&router, &uuid, &json!({ "KMSKeyArn": key_arn })).await;
            assert_eq!(
                (sealed.status, sealed.string("State").as_deref()),
                (202, Some(accepted_update_state(polls, polls))),
                "case {case:?}: the update naming the key must be accepted, got {} {}",
                sealed.status,
                sealed.text()
            );
            await_mapping_state(&router, case, &uuid, settles_into).await;
        }

        assert_sealed(
            &router,
            case,
            "under the key",
            &uuid,
            &event_source,
            &key_arn,
            &criteria,
        )
        .await;

        // The empty value the member's pattern admits names no key, so this is what STOPS the
        // encryption — and the listing starts reporting the very criteria it withheld.
        let cleared = update_mapping(&router, &uuid, &json!({ "KMSKeyArn": "" })).await;
        assert_eq!(
            (cleared.status, cleared.string("State").as_deref()),
            (202, Some(accepted_update_state(polls, polls))),
            "case {case:?}: the update clearing the key must be accepted, got {} {}",
            cleared.status,
            cleared.text()
        );
        await_mapping_state(&router, case, &uuid, settles_into).await;
        assert_unsealed(
            &router,
            case,
            "after the key is cleared",
            &uuid,
            &event_source,
            &criteria,
        )
        .await;

        // Nothing about the clearing is a one-way latch: naming a key again seals the same
        // criteria again, so the visibility follows the key the mapping holds and not the history
        // of the calls that set it.
        let resealed = update_mapping(&router, &uuid, &json!({ "KMSKeyArn": key_arn })).await;
        assert_eq!(
            (resealed.status, resealed.string("State").as_deref()),
            (202, Some(accepted_update_state(polls, polls))),
            "case {case:?}: the update naming the key again must be accepted, got {} {}",
            resealed.status,
            resealed.text()
        );
        await_mapping_state(&router, case, &uuid, settles_into).await;
        assert_sealed(
            &router,
            case,
            "under the key again",
            &uuid,
            &event_source,
            &key_arn,
            &criteria,
        )
        .await;
    }
}
