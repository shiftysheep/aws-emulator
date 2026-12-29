// SPDX-License-Identifier: CC0-1.0

//! One body resolves a replayed `ClientToken` for every `Create*` of this service.
//!
//! A create carrying a token looks it up in its resource type's index, resolves it
//! through the store that index points into, and answers with the stored record only when
//! that record is the resource this request addresses; a token that minted another
//! resource is refused instead, with the one sentence this service words such a refusal
//! with. All four creates go through the same body for that, so this suite drives one
//! table over all four: each row is one create, run under several token forms, and the
//! same three assertions are made for every row — the retry answers with the resource the
//! token minted, the crossed replay is refused with the shared sentence, and the refused
//! call creates nothing.
//!
//! Every assertion goes over the wire through the same [`MultiServiceRouter`] the
//! production emulator mounts (see `harness.rs`), so an answer that is not computed from
//! persisted state cannot pass.

use serde_json::{json, Value};
use service_com_amazonaws_appintegrations_amazonappintegrationservice::state::{
    client_token_minted_other_resource, APPLICATION_RESOURCE, DATA_INTEGRATION_ASSOCIATION_RESOURCE,
    DATA_INTEGRATION_IDENTIFIER_MEMBER, DATA_INTEGRATION_RESOURCE, EVENT_INTEGRATION_RESOURCE,
    NAMESPACE_MEMBER, NAME_MEMBER,
};

use super::harness::{encode_label, Emulator, REGION};

/// The creates whose replay scope this suite covers: every `Create*` this service
/// publishes that takes a `ClientToken` (`smithy_query(query="digest")`: `CreateApplication`,
/// `CreateEventIntegration`, `CreateDataIntegration` and
/// `CreateDataIntegrationAssociation` each carry an `@idempotencyToken`).
#[derive(Clone, Copy, Debug)]
enum Create {
    Application,
    EventIntegration,
    DataIntegration,
    DataIntegrationAssociation,
}

const CREATES: [Create; 4] = [
    Create::Application,
    Create::EventIntegration,
    Create::DataIntegration,
    Create::DataIntegrationAssociation,
];

/// One request a create can make under a token: where it goes, the body it carries, and
/// the sentence this service must refuse that body with when the token already minted a
/// DIFFERENT resource than the one this request addresses.
struct Addressed {
    uri: String,
    body: Value,
    refusal: String,
}

/// One row of the table: two requests of the same create addressing two different
/// resources, the response member that identifies the resource a create minted, and the
/// listing that shows what the refused call left behind.
struct Row {
    first: Addressed,
    second: Addressed,
    identifying_member: &'static str,
    listing_uri: String,
    listing_member: &'static str,
}

/// Create one DataIntegration through the wire and answer the `Id` it minted, so a case
/// about associations has a real parent to associate.
async fn parent_integration(emulator: &Emulator, kms_key: &str, name: &str) -> String {
    let reply = emulator
        .send(
            "POST",
            "/dataIntegrations",
            REGION,
            Some(json!({ "Name": name, "KmsKey": kms_key })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "CreateDataIntegration must succeed so a case has a parent integration, got {} / {}",
        reply.status, reply.body
    );
    reply.string("Id").expect("the create reported an Id")
}

/// The row `create` is exercised with on `emulator`, every request carrying `token`.
async fn row(create: Create, emulator: &Emulator, token: &str) -> Row {
    match create {
        Create::Application => {
            // An application is identified by its (`Namespace`, `Name`) PAIR, so the two
            // requests differ in both halves of it.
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
            let refusal = |namespace: &str, name: &str| {
                client_token_minted_other_resource(
                    APPLICATION_RESOURCE,
                    &[(NAMESPACE_MEMBER, namespace), (NAME_MEMBER, name)],
                )
            };
            Row {
                first: Addressed {
                    uri: "/applications".to_string(),
                    body: body("ns-one", "minted"),
                    refusal: refusal("ns-one", "minted"),
                },
                second: Addressed {
                    uri: "/applications".to_string(),
                    body: body("ns-two", "other"),
                    refusal: refusal("ns-two", "other"),
                },
                identifying_member: "Id",
                listing_uri: "/applications".to_string(),
                listing_member: "Applications",
            }
        }
        Create::EventIntegration => {
            let body = |name: &str| {
                json!({
                    "Name": name,
                    "EventBridgeBus": "default",
                    "EventFilter": { "Source": "aws.partner/demo" },
                    "ClientToken": token,
                })
            };
            let refusal = |name: &str| {
                client_token_minted_other_resource(
                    EVENT_INTEGRATION_RESOURCE,
                    &[(NAME_MEMBER, name)],
                )
            };
            Row {
                first: Addressed {
                    uri: "/eventIntegrations".to_string(),
                    body: body("minted.integration"),
                    refusal: refusal("minted.integration"),
                },
                second: Addressed {
                    uri: "/eventIntegrations".to_string(),
                    body: body("other-integration"),
                    refusal: refusal("other-integration"),
                },
                identifying_member: "EventIntegrationArn",
                listing_uri: "/eventIntegrations".to_string(),
                listing_member: "EventIntegrations",
            }
        }
        Create::DataIntegration => {
            let kms_key = emulator.create_kms_key(REGION).await;
            let body = |name: &str| {
                json!({ "Name": name, "KmsKey": kms_key, "ClientToken": token })
            };
            let refusal = |name: &str| {
                client_token_minted_other_resource(DATA_INTEGRATION_RESOURCE, &[(NAME_MEMBER, name)])
            };
            Row {
                first: Addressed {
                    uri: "/dataIntegrations".to_string(),
                    body: body("minted_feed"),
                    refusal: refusal("minted_feed"),
                },
                second: Addressed {
                    uri: "/dataIntegrations".to_string(),
                    body: body("other-feed"),
                    refusal: refusal("other-feed"),
                },
                identifying_member: "Id",
                listing_uri: "/dataIntegrations".to_string(),
                listing_member: "DataIntegrations",
            }
        }
        Create::DataIntegrationAssociation => {
            // An association belongs to the integration the request names, so the two
            // requests address two different parents.
            let kms_key = emulator.create_kms_key(REGION).await;
            let minted_parent = parent_integration(emulator, &kms_key, "parent_one").await;
            let other_parent = parent_integration(emulator, &kms_key, "parent-two").await;
            let uri = |parent: &str| {
                format!("/dataIntegrations/{}/associations", encode_label(parent))
            };
            let refusal = |parent: &str| {
                client_token_minted_other_resource(
                    DATA_INTEGRATION_ASSOCIATION_RESOURCE,
                    &[(DATA_INTEGRATION_IDENTIFIER_MEMBER, parent)],
                )
            };
            Row {
                first: Addressed {
                    uri: uri(&minted_parent),
                    body: json!({ "ClientId": "minted", "ClientToken": token }),
                    refusal: refusal(&minted_parent),
                },
                second: Addressed {
                    uri: uri(&other_parent),
                    body: json!({ "ClientId": "other", "ClientToken": token }),
                    refusal: refusal(&other_parent),
                },
                identifying_member: "DataIntegrationAssociationId",
                // The refused call is aimed at the OTHER integration, so what it left
                // behind is read from that integration's associations.
                listing_uri: uri(&other_parent),
                listing_member: "DataIntegrationAssociations",
            }
        }
    }
}

/// The items one listing reports, by the member its page arrives on.
async fn listed(emulator: &Emulator, uri: &str, member: &str) -> Vec<Value> {
    let reply = emulator.send("GET", uri, REGION, None).await;
    assert_eq!(
        reply.status, 200,
        "listing {uri}: expected HTTP 200, got {} / {}",
        reply.status, reply.body
    );
    reply
        .field(member)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

#[tokio::test]
async fn every_create_resolves_a_replayed_client_token_the_same_way() {
    // The token forms the rows run under, including both published bounds of
    // `ClientToken` (`len 1..2048`, model: `smithy_query(query="operation",
    // operation="CreateApplication,CreateEventIntegration,CreateDataIntegration,CreateDataIntegrationAssociation")`).
    let tokens = [
        "t".to_string(),
        "11111111-2222-3333-4444-555555555555".to_string(),
        "z".repeat(2048),
    ];

    for create in CREATES {
        for token in &tokens {
            let case = format!("{create:?} / token len {}", token.len());
            let emulator = Emulator::new();
            let row = row(create, &emulator, token).await;

            let first = emulator
                .send("POST", &row.first.uri, REGION, Some(row.first.body.clone()))
                .await;
            assert_eq!(
                first.status, 200,
                "case {case}: expected the first create to succeed, got {} / {}",
                first.status, first.body
            );

            // A retry — the same token addressing the same resource — is answered with
            // the resource the token minted, not with a second one.
            let replay = emulator
                .send("POST", &row.first.uri, REGION, Some(row.first.body.clone()))
                .await;
            assert_eq!(
                replay.status, 200,
                "case {case}: expected a retry of the same resource to succeed, got {} / {}",
                replay.status, replay.body
            );
            assert_eq!(
                replay.field(row.identifying_member),
                first.field(row.identifying_member),
                "case {case}: expected the {} the first call minted, got {:?}",
                row.identifying_member,
                replay.field(row.identifying_member)
            );

            // What the listing the refused call would have added to reports before it,
            // so the refusal can be shown to have persisted nothing.
            let before = listed(&emulator, &row.listing_uri, row.listing_member).await;

            // The same token addressing ANOTHER resource is not a retry of this request:
            // it is refused, with the one sentence this service words that refusal with.
            let crossed = emulator
                .send(
                    "POST",
                    &row.second.uri,
                    REGION,
                    Some(row.second.body.clone()),
                )
                .await;
            assert_eq!(
                crossed.status, 400,
                "case {case}: expected HTTP 400 for a token that minted another resource, \
                 got {} / {}",
                crossed.status, crossed.body
            );
            assert_eq!(
                crossed.error_type, "InvalidRequestException",
                "case {case}: expected InvalidRequestException, got {:?}",
                crossed.error_type
            );
            assert_eq!(
                crossed.message().unwrap_or_default(),
                row.second.refusal,
                "case {case}: expected the shared refusal sentence {:?}, got {:?}",
                row.second.refusal,
                crossed.message()
            );

            // Nothing was created for the refused call.
            let left_behind = listed(&emulator, &row.listing_uri, row.listing_member).await;
            assert_eq!(
                left_behind, before,
                "case {case}: the refused create must persist nothing, got {left_behind:?}"
            );

            // And the resource the token did mint is still the one the retry reported.
            let after = emulator
                .send("POST", &row.first.uri, REGION, Some(row.first.body.clone()))
                .await;
            assert_eq!(
                after.field(row.identifying_member),
                first.field(row.identifying_member),
                "case {case}: the refused call must leave the minted resource untouched, \
                 got {:?}",
                after.field(row.identifying_member)
            );
        }
    }
}
