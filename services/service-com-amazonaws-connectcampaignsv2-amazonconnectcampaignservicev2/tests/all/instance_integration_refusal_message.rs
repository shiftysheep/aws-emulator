// SPDX-License-Identifier: CC0-1.0

//! What `DeleteConnectInstanceIntegration` SAYS when the instance is one this service
//! serves and the identity the request names is one it holds no integration under, end
//! to end over the wire.
//!
//! Every case drives real HTTP through the router the production entrypoint serves, so
//! each assertion exercises the restJson1 wire protocol, the modelled constraints and
//! the handlers together. The rule under test: that HTTP 404
//! `ResourceNotFoundException` carries the integration plane's ONE sentence about a
//! record it does not hold, composed from the REQUEST — the instance it addressed and
//! the `IntegrationIdentifier` member the identity was carried in — and from nothing
//! the instance happens to hold, so the crate states that sentence once and the wire
//! shows exactly it.
//!
//! The rows differ along what the rule generalises over: the integration kind (all
//! three members the `IntegrationIdentifier` union declares), the form of the instance
//! id (its length bounds, the punctuation its pattern admits, the uuid form a Connect
//! instance id takes), and what the instance holds when the identity is asked for —
//! nothing at all, an integration of every other kind, and the same kind under another
//! ARN.
//!
//! The CLASS this sentence belongs to, beside this service's other instance-scoped
//! 404s, is censused by `instance_refusal_messages.rs`; what the delete DOES to the
//! store is `connect_instance_integration_deletion.rs`.

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::{
    instance_integration_not_found_message, IntegrationKind,
};

use super::common::{call, error_code, error_message, onboard_instance, router, Harness};

/// The region every case here signs for; nothing in an integration record is
/// region-dependent — the ARNs it holds are the caller's — so one is enough.
const REGION: &str = "us-east-1";

/// One row per member of the `IntegrationIdentifier` union: the kind the crate names it
/// by, the member name the wire carries it under, the ARN member inside it, and an ARN
/// of the resource that member integrates
/// (`smithy_query(query="shape", shape="IntegrationIdentifier")`:
/// `CustomerProfilesIntegrationIdentifier$domainArn`,
/// `QConnectIntegrationIdentifier$knowledgeBaseArn` and
/// `LambdaIntegrationIdentifier$functionArn`).
fn integration_kinds() -> Vec<(IntegrationKind, &'static str, &'static str, String)> {
    vec![
        (
            IntegrationKind::CustomerProfiles,
            "customerProfiles",
            "domainArn",
            "arn:aws:profile:us-east-1:000000000000:domains/unheld-domain".to_string(),
        ),
        (
            IntegrationKind::QConnect,
            "qConnect",
            "knowledgeBaseArn",
            "arn:aws:wisdom:us-east-1:000000000000:knowledge-base/11111111-2222-3333-4444-555555555555"
                .to_string(),
        ),
        (
            IntegrationKind::Lambda,
            "lambda",
            "functionArn",
            "arn:aws:lambda:us-east-1:000000000000:function:unheld-handler".to_string(),
        ),
    ]
}

/// Instance ids spanning `InstanceId` (len 1..256, pattern `^[-_.a-zA-Z0-9]+$`, from
/// `smithy_query(query="operation", operation="DeleteConnectInstanceIntegration")`):
/// the shortest id, the uuid form a Connect instance id takes, every punctuation
/// character the pattern admits, and the longest id the length bound allows.
fn instance_ids() -> Vec<(&'static str, String)> {
    vec![
        ("one character (length minimum)", "a".to_string()),
        (
            "uuid form",
            "3f1c0b2e-4d5a-4b6c-8d9e-0a1b2c3d4e5f".to_string(),
        ),
        ("every admitted punctuation", "A-z_0.9".to_string()),
        ("256 characters (length maximum)", "i".repeat(256)),
    ]
}

/// The sentence this plane states, spelled out HERE rather than taken from the crate,
/// so the assertion pins the WORDING and not merely the fact that the handler calls the
/// crate's helper.
fn expected_message(instance: &str, member: &str) -> String {
    format!(
        "Connect instance {instance} has no {member} integration under the \
         integrationIdentifier provided"
    )
}

/// `DeleteConnectInstanceIntegration` for `instance` under `identifier`.
async fn delete_integration(
    router: &Harness,
    instance: &str,
    identifier: &Value,
) -> (u16, Value) {
    call(
        router,
        REGION,
        "POST",
        &format!("/v2/connect-instance/{instance}/integrations/delete"),
        &json!({"integrationIdentifier": identifier}),
    )
    .await
}

/// `PutConnectInstanceIntegration` for `instance` with `config`.
async fn put_integration(router: &Harness, instance: &str, config: &Value) -> (u16, Value) {
    call(
        router,
        REGION,
        "PUT",
        &format!("/v2/connect-instance/{instance}/integrations"),
        &json!({"integrationConfig": config}),
    )
    .await
}

/// The integration summaries `instance` holds, read through the list.
async fn held(router: &Harness, instance: &str, case: &str) -> Vec<Value> {
    let (status, body) = call(
        router,
        REGION,
        "GET",
        &format!("/v2/connect-instance/{instance}/integrations"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the list, got {status} {body}"
    );
    body.get("integrationSummaryList")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `IntegrationConfig` for `member` under `arn`: the same union member the
/// identifier carries, with the members the config form additionally requires —
/// `CustomerProfilesIntegrationConfig$objectTypeNames` is required and carries no
/// length bound, so the empty map it admits is what a seed row uses
/// (`smithy_query(query="shape", shape="CustomerProfilesIntegrationConfig")`).
fn config_for(member: &str, arn_member: &str, arn: &str) -> Value {
    match member {
        "customerProfiles" => json!({member: {arn_member: arn, "objectTypeNames": {}}}),
        _ => json!({member: {arn_member: arn}}),
    }
}

#[tokio::test]
async fn an_unheld_identity_is_refused_with_the_planes_one_sentence() {
    for (id_case, instance) in instance_ids() {
        let router = router();
        onboard_instance(&router, REGION, &instance).await;

        for (kind, member, arn_member, arn) in integration_kinds() {
            let case = format!("{member} / {id_case}");
            let identifier = json!({member: {arn_member: arn}});
            let (status, body) = delete_integration(&router, &instance, &identifier).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected HTTP 404 for an identity the instance holds no \
                 integration under, got {status} {body}"
            );
            assert!(
                error_code(&body).ends_with("ResourceNotFoundException"),
                "case {case:?}: expected ResourceNotFoundException, got {:?}",
                error_code(&body)
            );
            let message = error_message(&body).to_string();
            assert_eq!(
                message,
                expected_message(&instance, member),
                "case {case:?}: expected the integration plane's own text, got {message:?}"
            );
            // The crate's helper is what the handler calls, so the wording pinned above
            // is pinned at its single home too.
            assert_eq!(
                message,
                instance_integration_not_found_message(&instance, kind),
                "case {case:?}: the wire text drifted from the crate's own, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_sentence_names_the_kind_the_request_asked_under() {
    // What the instance HOLDS is no part of the sentence: with an integration of every
    // kind stored, and one of the asked kind stored under another ARN, each refusal
    // still names the kind the REQUEST carried the identity in.
    let router = router();
    let instance = "integration-refusal-wording";
    onboard_instance(&router, REGION, instance).await;

    for (_, member, arn_member, arn) in integration_kinds() {
        let config = config_for(member, arn_member, &format!("{arn}-held"));
        let (status, body) = put_integration(&router, instance, &config).await;
        assert_eq!(
            status, 200,
            "case \"seed {member}\": expected HTTP 200 from the put, got {status} {body}"
        );
    }
    // What the instance holds, read back through the list: the baseline each refusal
    // below must leave exactly as it is.
    let seeded = held(&router, instance, "seeded").await;
    assert_eq!(
        seeded.len(),
        integration_kinds().len(),
        "case \"seeded\": expected one integration of every kind to be held, got {seeded:?}"
    );

    for (kind, member, arn_member, arn) in integration_kinds() {
        // Each row names the kind the instance DOES hold, under an ARN it does not.
        let identifier = json!({member: {arn_member: arn}});
        let (status, body) = delete_integration(&router, instance, &identifier).await;
        assert_eq!(
            status, 404,
            "case {member:?}: expected HTTP 404 for an ARN the instance holds no \
             integration under, got {status} {body}"
        );
        let message = error_message(&body).to_string();
        assert_eq!(
            message,
            expected_message(instance, member),
            "case {member:?}: expected the asked kind to be named, got {message:?}"
        );
        assert_eq!(
            message,
            instance_integration_not_found_message(instance, kind),
            "case {member:?}: the wire text drifted from the crate's own, got {message:?}"
        );

        // A refusal removes nothing: every seeded record is still held.
        let remaining = held(&router, instance, member).await;
        assert_eq!(
            remaining, seeded,
            "case {member:?}: a refused delete must remove nothing, got {remaining:?}"
        );
    }
}
