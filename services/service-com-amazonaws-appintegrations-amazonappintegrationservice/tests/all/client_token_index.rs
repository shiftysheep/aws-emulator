// SPDX-License-Identifier: CC0-1.0

//! The ONE bounded "remember a `ClientToken`" path, driven through an operation of every
//! index that is written by it.
//!
//! Each `Create*` of this service writes the token it was given into the idempotency
//! index of the resource it minted, through the single bound the state module holds — so
//! a retry carrying that token answers with the resource the first call made, for every
//! one of the four indexes (application, event integration, data integration, data
//! integration association), and no index can serve a resource it never minted.
//!
//! Every assertion goes over the wire through the same [`MultiServiceRouter`] the
//! production emulator mounts (see `harness.rs`), so a reply that is not computed from
//! persisted state cannot pass.
//!
//! The eviction half of that one bound — at the ceiling, dropping the entries whose
//! minted resource is gone — is unit-tested per index in `src/state.rs`, because
//! filling an index to its ceiling over the wire takes as many creates as the store
//! itself holds.
//!
//! The small listing helper and token table below stay local to this suite rather than
//! being shared with `client_token_scope.rs`: lifting that suite's copies would edit a
//! suite this refactor must leave untouched.
//!
//! The test is a table: the rows differ along what the rule generalises over — which
//! create (hence which index and which store it validates its entries against), the
//! member the identity is reported on, and the form and length of the token itself
//! (`ClientToken` is `len 1..2048`, model: `smithy_query(query="operation",
//! operation="CreateApplication,CreateEventIntegration,CreateDataIntegration,\
//! CreateDataIntegrationAssociation")`).

use serde_json::{json, Value};

use super::harness::{encode_label, Emulator, REGION};

/// One create, as the shared index path sees it: where it is sent, the body that
/// identifies the resource it makes, the member its reply reports that resource's
/// identity on, and the listing that reads the store back.
struct Create {
    case: String,
    uri: String,
    body: Value,
    identity: &'static str,
    listing: String,
    listed_member: &'static str,
}

/// The items one listing reports, read off the wire.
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

/// Create one data integration to hang an association off, answering its `Id`.
async fn parent_integration(emulator: &Emulator, kms_key: &str, name: &str) -> String {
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
        "case {name:?}: CreateDataIntegration must succeed so the association has a \
         parent, got {} / {}",
        reply.status,
        reply.body
    );
    reply.string("Id").expect("the create reported an Id")
}

#[tokio::test]
async fn a_retry_under_a_remembered_token_answers_with_the_resource_it_minted() {
    // Both published bounds of `ClientToken` (`len 1..2048`) and a client-generated
    // UUID in between.
    let tokens = [
        "t".to_string(),
        "11111111-2222-3333-4444-555555555555".to_string(),
        "z".repeat(2048),
    ];

    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;

    let mut creates = Vec::new();
    for token in &tokens {
        // The row's resources are named after the token's length so the rows of one
        // emulator address different resources.
        let suffix = token.len();
        let parent = parent_integration(&emulator, &kms_key, &format!("parent-{suffix}")).await;
        creates.extend([
            Create {
                case: format!("CreateApplication / token len {suffix}"),
                uri: "/applications".to_string(),
                body: json!({
                    "Name": format!("app-{suffix}"),
                    "Namespace": format!("ns-{suffix}"),
                    "ApplicationSourceConfig": {
                        "ExternalUrlConfig": { "AccessUrl": "https://example.com/app" }
                    },
                    "ClientToken": token,
                }),
                identity: "Id",
                listing: "/applications".to_string(),
                listed_member: "Applications",
            },
            Create {
                case: format!("CreateEventIntegration / token len {suffix}"),
                uri: "/eventIntegrations".to_string(),
                body: json!({
                    "Name": format!("event-{suffix}"),
                    "EventBridgeBus": "default",
                    "EventFilter": { "Source": "aws.partner/demo" },
                    "ClientToken": token,
                }),
                identity: "EventIntegrationArn",
                listing: "/eventIntegrations".to_string(),
                listed_member: "EventIntegrations",
            },
            Create {
                case: format!("CreateDataIntegration / token len {suffix}"),
                uri: "/dataIntegrations".to_string(),
                body: json!({
                    "Name": format!("data-{suffix}"),
                    "KmsKey": kms_key,
                    "ClientToken": token,
                }),
                identity: "Id",
                listing: "/dataIntegrations".to_string(),
                listed_member: "DataIntegrations",
            },
            Create {
                case: format!("CreateDataIntegrationAssociation / token len {suffix}"),
                uri: format!("/dataIntegrations/{}/associations", encode_label(&parent)),
                body: json!({ "ClientId": format!("client-{suffix}"), "ClientToken": token }),
                identity: "DataIntegrationAssociationId",
                listing: format!("/dataIntegrations/{}/associations", encode_label(&parent)),
                listed_member: "DataIntegrationAssociations",
            },
        ]);
    }

    for create in creates {
        let Create {
            case,
            uri,
            body,
            identity,
            listing,
            listed_member,
        } = create;

        let before = listed(&emulator, &listing, listed_member).await.len();

        let first = emulator.send("POST", &uri, REGION, Some(body.clone())).await;
        assert_eq!(
            first.status, 200,
            "case {case}: expected the first create to succeed, got {} / {}",
            first.status, first.body
        );
        let minted = first.field(identity).cloned();
        assert!(
            minted.is_some(),
            "case {case}: expected the create to report {identity}, got {}",
            first.body
        );

        // The retry: the same token addressing the same resource is answered with the
        // resource the token already minted.
        let replay = emulator.send("POST", &uri, REGION, Some(body)).await;
        assert_eq!(
            replay.status, 200,
            "case {case}: expected the retry to succeed, got {} / {}",
            replay.status, replay.body
        );
        assert_eq!(
            replay.field(identity).cloned(),
            minted,
            "case {case}: expected the retry to report the {identity} the first call \
             minted ({minted:?}), got {:?}",
            replay.field(identity)
        );

        // And it created nothing: the store holds exactly the one resource the token
        // minted on top of whatever the earlier rows left.
        let after = listed(&emulator, &listing, listed_member).await.len();
        assert_eq!(
            after,
            before + 1,
            "case {case}: expected the retry to create nothing, so {} stored resources, \
             got {after}",
            before + 1
        );
    }
}
