// SPDX-License-Identifier: CC0-1.0

//! The three CONFLICTS AppFlow words for a caller, end to end over HTTP.
//!
//! The rules under test:
//!
//! 1. an operation whose `clientToken` is an `@idempotencyToken` decides a retry by the
//!    idempotency RECORD it kept for that token, so a replay whose body differs from the
//!    recorded request is the modelled conflict with that record — HTTP 409
//!    `ConflictException` carrying one fixed sentence that takes no value from the request —
//!    whichever operation is replayed, while a replay whose body is identical is answered
//!    with the first result;
//! 2. a second `CreateConnectorProfile` under a name the account already holds is refused
//!    with a fixed sentence that names the class of the conflict and nothing of the request;
//! 3. an unforced `DeleteConnectorProfile` of a profile a flow still names is refused with a
//!    sentence carrying the name the request addressed and the flows the store holds that
//!    name it.
//!
//! Every case drives the service through the same router a client reaches, and every
//! sentence is compared in FULL: a client that tells one conflict from another does it by
//! the words.

use serde_json::{json, Value};
use service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::state::idempotency_record_does_not_match_request;

use super::connector_profiles::{appflow_with_iam, CREATE as CREATE_CONNECTOR_PROFILE};
use super::flow_lifecycle::{
    appflow, appflow_with_engine, call, map_task, on_demand_trigger, s3_destination, s3_source,
    salesforce_source, Answer,
};

/// `DeleteConnectorProfile`'s HTTP binding
/// (`smithy_query(query="operation", operation="DeleteConnectorProfile")`: POST
/// `/delete-connector-profile`).
const DELETE_CONNECTOR_PROFILE: &str = "/delete-connector-profile";

/// The message of the conflict a replayed idempotency token whose body differs is refused
/// with, written out in full rather than read from the crate so this suite pins the words.
const IDEMPOTENCY_RECORD_CONFLICT: &str = "Conflict executing request: The request body hash \
                                           values of the idempotency record and the request do \
                                           not match or the idempotency record has expired.";

/// The message a second connector profile of one name is refused with, in full.
const PROFILE_ALREADY_EXISTS: &str = "Conflict executing request: Connector profile already \
                                      exists.";

/// What the refusal `answer` has to be for a replayed token whose body changed: the modelled
/// conflict, with the one sentence AppFlow states for it.
fn assert_idempotency_record_conflict(case: &str, answer: &Answer) {
    assert_eq!(
        (answer.status, answer.error.as_str()),
        (409, "ConflictException"),
        "case {case:?}: expected the modelled 409 ConflictException, got {} {:?}",
        answer.status,
        answer.body
    );
    assert_eq!(
        answer.string("message"),
        IDEMPOTENCY_RECORD_CONFLICT,
        "case {case:?}: expected the idempotency-record conflict sentence, got {:?}",
        answer.get("message")
    );
}

/// The sentence the service builds is the sentence AWS words, so a handler and this suite
/// cannot drift apart over it.
#[test]
fn the_idempotency_record_conflict_is_one_fixed_sentence() {
    assert_eq!(
        idempotency_record_does_not_match_request(),
        IDEMPOTENCY_RECORD_CONFLICT,
        "expected the service's own sentence to be AWS's, got {:?}",
        idempotency_record_does_not_match_request()
    );
}

/// A `CreateFlow` replayed under its token with a changed body is the conflict; an identical
/// replay is the first result.
///
/// The rows differ along the members a definition is made of, because the rule is about the
/// BODY differing and not about which member differs.
#[tokio::test]
async fn create_flow_refuses_a_replayed_token_with_a_changed_body() {
    for (case, mutation) in [
        ("a changed description", json!({"description": "changed"})),
        (
            "a changed source",
            json!({"sourceFlowConfig": s3_source("other-in")}),
        ),
        (
            "a changed task set",
            json!({"tasks": [map_task("id", "id"), map_task("name", "name")]}),
        ),
        ("added tags", json!({"tags": {"env": "test"}})),
    ] {
        let router = appflow();
        let request = json!({
            "flowName": "idempotent-create-flow",
            "description": "the first request",
            "triggerConfig": on_demand_trigger(),
            "sourceFlowConfig": s3_source("dupes-in"),
            "destinationFlowConfigList": [s3_destination("dupes-out")],
            "tasks": [map_task("id", "id")],
            "clientToken": "a-token-this-account-retries",
        });
        let first = call(&router, "/create-flow", &request).await;
        assert!(
            first.is_ok(),
            "case {case:?}: expected the first CreateFlow to succeed, got {} {:?}",
            first.status,
            first.body
        );

        // The same body under the same token is the FIRST result, not a conflict.
        let replayed = call(&router, "/create-flow", &request).await;
        assert_eq!(
            (replayed.status, replayed.string("flowArn").to_string()),
            (200, first.string("flowArn").to_string()),
            "case {case:?}: expected an identical replay to answer the first result, got {:?}",
            replayed.body
        );

        let mut changed = request.clone();
        for (member, value) in mutation.as_object().expect("the mutation is an object") {
            changed[member] = value.clone();
        }
        let refused = call(&router, "/create-flow", &changed).await;
        assert_idempotency_record_conflict(case, &refused);
    }
}

/// The same rule on every other operation of this service whose `clientToken` is an
/// `@idempotencyToken` and whose handler compares the body it was replayed with.
///
/// One case per operation, each driven on the harness that operation needs: the rule belongs
/// to the idempotency record rather than to any one resource, so all of them answer one
/// sentence.
#[tokio::test]
async fn every_token_bearing_operation_refuses_a_changed_replay_as_one_conflict() {
    // UpdateFlow: the flow exists, the first update applies, the replay with other tasks is
    // the conflict.
    let router = appflow();
    let flow_name = "idempotent-update-flow";
    let definition = |tasks: Value| {
        json!({
            "flowName": flow_name,
            "clientToken": "an-update-token-this-account-retries",
            "triggerConfig": on_demand_trigger(),
            "sourceFlowConfig": s3_source("update-in"),
            "destinationFlowConfigList": [s3_destination("update-out")],
            "tasks": tasks,
        })
    };
    let created = call(
        &router,
        "/create-flow",
        &json!({
            "flowName": flow_name,
            "triggerConfig": on_demand_trigger(),
            "sourceFlowConfig": s3_source("update-in"),
            "destinationFlowConfigList": [s3_destination("update-out")],
            "tasks": [map_task("id", "id")],
        }),
    )
    .await;
    assert!(
        created.is_ok(),
        "setup: expected CreateFlow to succeed, got {} {:?}",
        created.status,
        created.body
    );
    let updated = call(
        &router,
        "/update-flow",
        &definition(json!([map_task("id", "key")])),
    )
    .await;
    assert!(
        updated.is_ok(),
        "setup: expected the first UpdateFlow to succeed, got {} {:?}",
        updated.status,
        updated.body
    );
    let refused = call(
        &router,
        "/update-flow",
        &definition(json!([map_task("id", "other_key")])),
    )
    .await;
    assert_idempotency_record_conflict("UpdateFlow replayed with other tasks", &refused);

    // RegisterConnector: the registration exists, the replay with another description is the
    // conflict.
    let registration = |description: &str| {
        json!({
            "connectorLabel": "AcmeCrm",
            "description": description,
            "connectorProvisioningType": "LAMBDA",
            "connectorProvisioningConfig": {
                "lambda": {
                    "lambdaArn": "arn:aws:lambda:us-east-1:000000000000:function:acme-crm",
                },
            },
            "clientToken": "a-registration-token-this-account-retries",
        })
    };
    let registered = call(&router, "/register-connector", &registration("the first")).await;
    assert!(
        registered.is_ok(),
        "setup: expected RegisterConnector to succeed, got {} {:?}",
        registered.status,
        registered.body
    );
    let refused = call(&router, "/register-connector", &registration("changed")).await;
    assert_idempotency_record_conflict("RegisterConnector replayed with another description", &refused);

    // CreateConnectorProfile: the profile exists, the replay with another instance URL is the
    // conflict.
    let (with_iam, _engine) = appflow_with_iam();
    let profile = |instance_url: &str| {
        json!({
            "connectorProfileName": "idempotent-profile",
            "connectorType": "Salesforce",
            "connectionMode": "Public",
            "clientToken": "a-profile-token-this-account-retries",
            "connectorProfileConfig": {
                "connectorProfileProperties": {
                    "Salesforce": { "instanceUrl": instance_url },
                },
            },
        })
    };
    let stored = call(
        &with_iam,
        CREATE_CONNECTOR_PROFILE,
        &profile("https://example.my.salesforce.com"),
    )
    .await;
    assert!(
        stored.is_ok(),
        "setup: expected CreateConnectorProfile to succeed, got {} {:?}",
        stored.status,
        stored.body
    );
    let refused = call(
        &with_iam,
        CREATE_CONNECTOR_PROFILE,
        &profile("https://other.my.salesforce.com"),
    )
    .await;
    assert_idempotency_record_conflict(
        "CreateConnectorProfile replayed with another instance URL",
        &refused,
    );
}

/// A second profile under a name the account already holds is refused with a sentence that
/// carries nothing of the request — the names in the rows differ in the characters
/// `ConnectorProfileName` admits (`smithy_query(query="shape", shape="ConnectorProfileName")`:
/// `^[\w/!@#+=.-]+$`), and the one sentence is the answer for every one of them.
#[tokio::test]
async fn a_second_connector_profile_of_one_name_is_refused_with_a_fixed_sentence() {
    for name in ["sales", "data/lake-1", "team#9+west.eu", "zzz_sink=9"] {
        let (router, _engine) = appflow_with_iam();
        let body = |instance_url: &str, token: &str| {
            json!({
                "connectorProfileName": name,
                "connectorType": "Salesforce",
                "connectionMode": "Public",
                "clientToken": token,
                "connectorProfileConfig": {
                    "connectorProfileProperties": {
                        "Salesforce": { "instanceUrl": instance_url },
                    },
                },
            })
        };
        let first = call(
            &router,
            CREATE_CONNECTOR_PROFILE,
            &body("https://example.my.salesforce.com", "first-token"),
        )
        .await;
        assert!(
            first.is_ok(),
            "case {name:?}: expected the first create to succeed, got {} {:?}",
            first.status,
            first.body
        );

        let refused = call(
            &router,
            CREATE_CONNECTOR_PROFILE,
            &body("https://second.my.salesforce.com", "second-token"),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error.as_str()),
            (409, "ConflictException"),
            "case {name:?}: expected the modelled 409 ConflictException, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.string("message"),
            PROFILE_ALREADY_EXISTS,
            "case {name:?}: expected the fixed duplicate-name sentence, got {:?}",
            refused.get("message")
        );
        assert!(
            !refused.string("message").contains(name),
            "case {name:?}: expected the sentence to carry no value from the request, got {:?}",
            refused.get("message")
        );
    }
}

/// An unforced delete of a profile a flow still names is refused with the profile the request
/// addressed and the flows the store holds that name it; `forceDelete` takes it anyway.
///
/// The rows differ along what the sentence's two values come from: which profile is addressed,
/// and how many flows name it.
#[tokio::test]
async fn an_in_use_connector_profile_delete_names_the_profile_and_its_flows() {
    // (case, the profile the flows name, the flows that name it, the flows the sentence lists)
    for (case, profile, flows) in [
        (
            "one flow names the profile",
            "salesforce-profile",
            vec!["contacts-to-s3"],
        ),
        (
            "two flows name the profile",
            "salesforce-profile",
            vec!["archive-contacts", "contacts-to-s3"],
        ),
        (
            "another profile of the same account",
            "marketo-profile",
            vec!["leads-to-s3"],
        ),
    ] {
        let (router, _engine) = appflow_with_engine();
        // Created in the order the flows are listed in, which is NOT the order the store
        // holds them in: the sentence lists the flows the store holds, so a case whose two
        // flows arrive in one order and are listed in another is what shows it.
        for flow_name in flows.iter().rev() {
            let created = call(
                &router,
                "/create-flow",
                &json!({
                    "flowName": flow_name,
                    "triggerConfig": on_demand_trigger(),
                    "sourceFlowConfig": source_through(profile),
                    "destinationFlowConfigList": [s3_destination("contacts")],
                    "tasks": [],
                }),
            )
            .await;
            assert!(
                created.is_ok(),
                "case {case:?}: expected CreateFlow for {flow_name} to succeed, got {} {:?}",
                created.status,
                created.body
            );
        }

        let refused = call(
            &router,
            DELETE_CONNECTOR_PROFILE,
            &json!({ "connectorProfileName": profile }),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error.as_str()),
            (409, "ConflictException"),
            "case {case:?}: expected the modelled 409 ConflictException, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.string("message"),
            format!(
                "Conflict executing request: Connector profile: {profile} is associated with \
                 one or more flows. If you still want to delete it, then make delete request \
                 with forceDelete flag as true. Some of the associated flows are: [{listed}]",
                listed = flows.join(", ")
            ),
            "case {case:?}: expected the in-use sentence to name the profile and its flows, got \
             {:?}",
            refused.get("message")
        );

        let forced = call(
            &router,
            DELETE_CONNECTOR_PROFILE,
            &json!({ "connectorProfileName": profile, "forceDelete": true }),
        )
        .await;
        assert!(
            forced.is_ok(),
            "case {case:?}: expected forceDelete to take the profile anyway, got {} {:?}",
            forced.status,
            forced.body
        );
    }
}

/// A source that reads through the connector profile `profile` names: the fixture source of
/// the connector that profile is an instance of, so a case can name either fixture profile.
fn source_through(profile: &str) -> Value {
    match profile {
        "marketo-profile" => json!({
            "connectorType": "Marketo",
            "connectorProfileName": profile,
            "sourceConnectorProperties": { "Marketo": { "object": "Lead" } }
        }),
        _ => salesforce_source("Contact"),
    }
}
