// SPDX-License-Identifier: CC0-1.0

//! What the `ClientToken`-scope refusal SAYS, for every `Create*` of this service.
//!
//! A token replayed against another resource than the one it minted is refused rather
//! than answered with a resource the caller did not name
//! (`client_token_scope.rs` covers that), and the sentence reports the resource TYPE
//! together with every member THIS REQUEST identified its resource by, each labelled
//! with the member's modelled name and carrying the value the request sent. A
//! service-minted identifier the caller never sent cannot appear in it: a caller must be
//! able to match the sentence against its own request.
//!
//! The tables' rows differ along what the rule generalises over — which create, how many
//! members the request identifies its resource by, the FORM the request addresses the
//! resource by (a data integration association's parent arrives as the minted id or as
//! the ARN), and the form and length of the token.

use serde_json::{json, Value};
use service_com_amazonaws_appintegrations_amazonappintegrationservice::state::client_token_minted_other_resource;

use super::harness::{encode_label, Emulator, Reply, REGION};

/// The token forms every table below runs its rows under, including both published
/// bounds of `ClientToken` (`len 1..2048`, model: `smithy_query(query="operation",
/// operation="CreateDataIntegration,CreateEventIntegration,CreateApplication,\
/// CreateDataIntegrationAssociation")`).
const TOKENS: [&str; 2] = ["t", "11111111-2222-3333-4444-555555555555"];

/// The members each create identifies the resource it makes by, spelled as the model
/// spells them (`smithy_query(query="operation", operation="CreateApplication,\
/// CreateDataIntegration,CreateEventIntegration,CreateDataIntegrationAssociation")`:
/// `Namespace`+`Name`, `Name`, `Name`, and the `DataIntegrationIdentifier` URI label).
const NAME_MEMBER: &str = "Name";
const NAMESPACE_MEMBER: &str = "Namespace";
const DATA_INTEGRATION_IDENTIFIER_MEMBER: &str = "DataIntegrationIdentifier";

/// Assert `reply` is the modelled refusal (HTTP 400 `InvalidRequestException`) and that
/// its message is the scope sentence for `resource` addressed by `addressed`.
fn assert_refusal_names(case: &str, reply: &Reply, resource: &str, addressed: &[(&str, &str)]) {
    assert_eq!(
        reply.status, 400,
        "case {case}: expected HTTP 400 for a token that minted another resource, got {} / {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_type, "InvalidRequestException",
        "case {case}: expected InvalidRequestException, got {:?}",
        reply.error_type
    );
    let expected = client_token_minted_other_resource(resource, addressed);
    assert_eq!(
        reply.message().unwrap_or_default(),
        expected,
        "case {case}: expected {expected:?}, got {:?}",
        reply.message()
    );
}

/// Create one DataIntegration and answer `(Id, Arn)`.
async fn create_integration(emulator: &Emulator, kms_key: &str, name: &str) -> (String, String) {
    let reply = emulator
        .send(
            "POST",
            "/dataIntegrations",
            REGION,
            Some(json!({ "Name": name, "KmsKey": kms_key, "SourceURI": "s3://feed-bucket" })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "CreateDataIntegration must succeed so a case has an integration, got {} / {}",
        reply.status, reply.body
    );
    (
        reply.string("Id").expect("the create reported an Id"),
        reply.string("Arn").expect("the create reported an ARN"),
    )
}

/// `CreateDataIntegrationAssociation`:
/// `POST /dataIntegrations/{DataIntegrationIdentifier}/associations`.
async fn associate(emulator: &Emulator, integration: &str, body: Value) -> Reply {
    emulator
        .send(
            "POST",
            &format!(
                "/dataIntegrations/{}/associations",
                encode_label(integration)
            ),
            REGION,
            Some(body),
        )
        .await
}

/// The associations one integration reports (an absent member is an empty page).
async fn listed_associations(emulator: &Emulator, integration: &str) -> Vec<Value> {
    let reply = emulator
        .send(
            "GET",
            &format!(
                "/dataIntegrations/{}/associations",
                encode_label(integration)
            ),
            REGION,
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "listing the associations of {integration} must succeed, got {} / {}",
        reply.status, reply.body
    );
    reply
        .field("DataIntegrationAssociations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

#[tokio::test]
async fn an_association_replay_reports_the_parent_identifier_the_request_sent() {
    for token in TOKENS {
        // Rows differ in the FORM the request addresses the association's parent by:
        // both forms `Identifier` resolves — the minted `Id` and the `Arn` built from it.
        for by_arn in [false, true] {
            let case = format!("token len {} / by_arn {by_arn}", token.len());
            let emulator = Emulator::new();
            let kms_key = emulator.create_kms_key(REGION).await;
            let (first_id, _) = create_integration(&emulator, &kms_key, "integration-a").await;
            let (second_id, second_arn) =
                create_integration(&emulator, &kms_key, "integration-b").await;

            let minted = associate(
                &emulator,
                &first_id,
                json!({ "ClientId": "minted", "ClientToken": token }),
            )
            .await;
            assert_eq!(
                minted.status, 200,
                "case {case}: expected the first create to succeed, got {} / {}",
                minted.status, minted.body
            );

            // The SAME token aimed at the other integration is not a retry of this
            // request: the refusal reports the parent as the request addressed it.
            let addressed = if by_arn { &second_arn } else { &second_id };
            let crossed = associate(
                &emulator,
                addressed,
                json!({ "ClientId": "crossed", "ClientToken": token }),
            )
            .await;
            assert_refusal_names(
                &case,
                &crossed,
                "DataIntegrationAssociation",
                &[(DATA_INTEGRATION_IDENTIFIER_MEMBER, addressed)],
            );

            // Addressed by its ARN, the sentence carries no value the caller never sent:
            // the id this service minted for the parent is not in it.
            if by_arn {
                let message = crossed.message().unwrap_or_default();
                assert!(
                    !message.contains(&format!(": {second_id}.")),
                    "case {case}: the refusal must not report the minted id {second_id:?} \
                     the request never sent, got {message:?}"
                );
            }

            // The refused create left nothing behind.
            assert_eq!(
                listed_associations(&emulator, &second_id).await,
                Vec::<Value>::new(),
                "case {case}: the refused create must leave the other integration \
                 unassociated"
            );
        }
    }
}

#[tokio::test]
async fn the_association_replay_sentence_is_worded_as_the_service_words_it() {
    // One row pins the sentence itself, so the shared template cannot drift: the
    // resource type the token already minted something else of, then the member this
    // request identified its resource by with the value it sent.
    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;
    let (first_id, _) = create_integration(&emulator, &kms_key, "worded-a").await;
    let (second_id, _) = create_integration(&emulator, &kms_key, "worded-b").await;

    let minted = associate(
        &emulator,
        &first_id,
        json!({ "ClientId": "minted", "ClientToken": "t" }),
    )
    .await;
    assert_eq!(
        minted.status, 200,
        "expected the first create to succeed, got {} / {}",
        minted.status, minted.body
    );

    let crossed = associate(
        &emulator,
        &second_id,
        json!({ "ClientId": "crossed", "ClientToken": "t" }),
    )
    .await;
    let expected = format!(
        "The ClientToken of this request already created another DataIntegrationAssociation \
         than the one with DataIntegrationIdentifier: {second_id}."
    );
    assert_eq!(
        crossed.message().unwrap_or_default(),
        expected,
        "expected {expected:?}, got {:?}",
        crossed.message()
    );
}

#[tokio::test]
async fn every_create_reports_the_members_its_request_identified_the_resource_by() {
    // Rows differ in WHICH create answers the refusal and in how many members its
    // request identifies the resource by: one `Name`, a (`Namespace`, `Name`) pair, and
    // the association's `DataIntegrationIdentifier`.
    for token in TOKENS {
        let case = format!("token len {}", token.len());
        let emulator = Emulator::new();
        let kms_key = emulator.create_kms_key(REGION).await;

        // CreateDataIntegration — identified by `Name`.
        let body = |name: &str| json!({ "Name": name, "KmsKey": kms_key, "ClientToken": token });
        let first = emulator
            .send("POST", "/dataIntegrations", REGION, Some(body("di-first")))
            .await;
        assert_eq!(
            first.status, 200,
            "case {case}: expected the first data integration to be created, got {} / {}",
            first.status, first.body
        );
        let crossed = emulator
            .send("POST", "/dataIntegrations", REGION, Some(body("di-second")))
            .await;
        assert_refusal_names(
            &format!("{case} / CreateDataIntegration"),
            &crossed,
            "DataIntegration",
            &[(NAME_MEMBER, "di-second")],
        );

        // CreateEventIntegration — identified by `Name`.
        let body = |name: &str| {
            json!({
                "Name": name,
                "EventBridgeBus": "default",
                "EventFilter": { "Source": "aws.partner/demo" },
                "ClientToken": token,
            })
        };
        let first = emulator
            .send("POST", "/eventIntegrations", REGION, Some(body("ei-first")))
            .await;
        assert_eq!(
            first.status, 200,
            "case {case}: expected the first event integration to be created, got {} / {}",
            first.status, first.body
        );
        let crossed = emulator
            .send("POST", "/eventIntegrations", REGION, Some(body("ei-second")))
            .await;
        assert_refusal_names(
            &format!("{case} / CreateEventIntegration"),
            &crossed,
            "EventIntegration",
            &[(NAME_MEMBER, "ei-second")],
        );

        // CreateApplication — identified by the (`Namespace`, `Name`) pair.
        let body = |namespace: &str, name: &str| {
            json!({
                "Name": name,
                "Namespace": namespace,
                "ApplicationSourceConfig": {
                    "ExternalUrlConfig": { "AccessUrl": "https://example.com/app" }
                },
                "ClientToken": token,
            })
        };
        let first = emulator
            .send(
                "POST",
                "/applications",
                REGION,
                Some(body("ns", "app-first")),
            )
            .await;
        assert_eq!(
            first.status, 200,
            "case {case}: expected the first application to be created, got {} / {}",
            first.status, first.body
        );
        let crossed = emulator
            .send(
                "POST",
                "/applications",
                REGION,
                Some(body("other-ns", "app-second")),
            )
            .await;
        assert_refusal_names(
            &format!("{case} / CreateApplication"),
            &crossed,
            "Application",
            &[
                (NAMESPACE_MEMBER, "other-ns"),
                (NAME_MEMBER, "app-second"),
            ],
        );

        // CreateDataIntegrationAssociation — identified by `DataIntegrationIdentifier`.
        let (parent_id, _) = create_integration(&emulator, &kms_key, "assoc-parent").await;
        let (other_id, _) = create_integration(&emulator, &kms_key, "assoc-other").await;
        let association_token = format!("{token}-association");
        let minted = associate(
            &emulator,
            &parent_id,
            json!({ "ClientId": "minted", "ClientToken": association_token }),
        )
        .await;
        assert_eq!(
            minted.status, 200,
            "case {case}: expected the first association to be created, got {} / {}",
            minted.status, minted.body
        );
        let crossed = associate(
            &emulator,
            &other_id,
            json!({ "ClientId": "crossed", "ClientToken": association_token }),
        )
        .await;
        assert_refusal_names(
            &format!("{case} / CreateDataIntegrationAssociation"),
            &crossed,
            "DataIntegrationAssociation",
            &[(DATA_INTEGRATION_IDENTIFIER_MEMBER, &other_id)],
        );
    }
}
