// SPDX-License-Identifier: CC0-1.0

//! The scope of an `@idempotencyToken` replay across every `Create*` of this service.
//!
//! A `ClientToken` makes a create repeatable, so a second call carrying the token of a
//! resource this service already minted is answered with that resource. That holds only
//! for a RETRY — a call addressing the SAME resource. A token replayed against another
//! resource asks for one the earlier call never created, so it is refused rather than
//! answered with a resource the caller did not name, and nothing is created for it.
//!
//! Every assertion goes over the wire through the same [`MultiServiceRouter`] the
//! production emulator mounts (see `harness.rs`): the identity each create keys on is
//! read back from the listing, so a reply that is not computed from persisted state
//! cannot pass.
//!
//! The tests are tables: the rows differ along what the rule generalises over — which
//! create, the form and length of the identifying members (`Name` is `len 1..255`,
//! `Namespace` `len 1..211`), which part of a two-member identity differs, and the form
//! and length of the token itself (`ClientToken` is `len 1..2048`).

use serde_json::{json, Value};

use super::harness::{Emulator, Reply, REGION};

/// The token forms every table below runs its rows under, including both published
/// bounds of `ClientToken` (`len 1..2048`, model: `smithy_query(query="operation",
/// operation="CreateDataIntegration,CreateEventIntegration,CreateApplication")`).
fn tokens() -> Vec<String> {
    vec![
        "t".to_string(),
        "11111111-2222-3333-4444-555555555555".to_string(),
        "z".repeat(2048),
    ]
}

/// The identity of one application as the API spells it: its (`Namespace`, `Name`)
/// pair, the two members `CreateApplication` identifies the resource it makes by.
type Identity<'a> = (&'a str, &'a str);

/// The items one listing reports, by the member the page arrives on.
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

/// The `Name` of every item one listing reports.
async fn listed_names(emulator: &Emulator, uri: &str, member: &str) -> Vec<String> {
    listed(emulator, uri, member)
        .await
        .iter()
        .map(|item| {
            item.get("Name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Assert `reply` is the refusal this service gives a token that minted another
/// resource: the modelled `InvalidRequestException` (HTTP 400), whose message says the
/// token already created something else than the resource the request addressed.
fn assert_refused_as_another_resource(case: &str, reply: &Reply, addressed: &[&str]) {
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
    let message = reply.message().unwrap_or_default();
    assert!(
        message.contains("ClientToken"),
        "case {case}: expected the refusal to name the ClientToken, got {message:?}"
    );
    for value in addressed {
        assert!(
            message.contains(value),
            "case {case}: expected the refusal to name the resource this request \
             addressed ({value:?}), got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_data_integration_token_replayed_against_another_name_is_refused() {
    // Rows differ in the form and length of both names, including `Name`'s published
    // upper bound (`len 1..255`, pattern `^[a-zA-Z0-9\/\._\-]+$`).
    let names: [(&str, &str); 3] = [
        ("first", "second"),
        ("one.dotted_name", "a"),
        ("short", &"n".repeat(255)),
    ];

    for token in tokens() {
        for (first_name, second_name) in names {
            let case = format!("token len {} / {first_name:?}", token.len());
            let emulator = Emulator::new();
            let kms_key = emulator.create_kms_key(REGION).await;
            let body = |name: &str| {
                json!({ "Name": name, "KmsKey": kms_key, "ClientToken": token })
            };

            let first = emulator
                .send("POST", "/dataIntegrations", REGION, Some(body(first_name)))
                .await;
            assert_eq!(
                first.status, 200,
                "case {case}: expected the first create to succeed, got {} / {}",
                first.status, first.body
            );

            // The token aimed at ANOTHER integration than the one it minted is not a
            // retry of this request.
            let crossed = emulator
                .send("POST", "/dataIntegrations", REGION, Some(body(second_name)))
                .await;
            assert_refused_as_another_resource(&case, &crossed, &[second_name]);

            // Nothing was created for the refused call, and the integration the token
            // did mint is untouched.
            let names_now = listed_names(&emulator, "/dataIntegrations", "DataIntegrations").await;
            assert_eq!(
                names_now,
                vec![first_name.to_string()],
                "case {case}: expected only the integration the token minted, got {names_now:?}"
            );

            // A real retry — the same token addressing the same resource — still
            // answers with the resource it minted.
            let replay = emulator
                .send("POST", "/dataIntegrations", REGION, Some(body(first_name)))
                .await;
            assert_eq!(
                replay.status, 200,
                "case {case}: expected a retry of the same resource to succeed, got {} / {}",
                replay.status, replay.body
            );
            assert_eq!(
                replay.field("Id"),
                first.field("Id"),
                "case {case}: expected the Id the first call minted, got {:?}",
                replay.field("Id")
            );
        }
    }
}

#[tokio::test]
async fn an_event_integration_token_replayed_against_another_name_is_refused() {
    // The same axis for the resource this create identifies by its `Name`.
    let names: [(&str, &str); 3] = [
        ("a-integration", "b-integration"),
        ("one.dotted_name", "a"),
        ("short", &"n".repeat(255)),
    ];

    for token in tokens() {
        for (first_name, second_name) in names {
            let case = format!("token len {} / {first_name:?}", token.len());
            let emulator = Emulator::new();
            let body = |name: &str| {
                json!({
                    "Name": name,
                    "EventBridgeBus": "default",
                    "EventFilter": { "Source": "aws.partner/demo" },
                    "ClientToken": token,
                })
            };

            let first = emulator
                .send("POST", "/eventIntegrations", REGION, Some(body(first_name)))
                .await;
            assert_eq!(
                first.status, 200,
                "case {case}: expected the first create to succeed, got {} / {}",
                first.status, first.body
            );

            let crossed = emulator
                .send("POST", "/eventIntegrations", REGION, Some(body(second_name)))
                .await;
            assert_refused_as_another_resource(&case, &crossed, &[second_name]);

            let names_now =
                listed_names(&emulator, "/eventIntegrations", "EventIntegrations").await;
            assert_eq!(
                names_now,
                vec![first_name.to_string()],
                "case {case}: expected only the integration the token minted, got {names_now:?}"
            );

            let replay = emulator
                .send("POST", "/eventIntegrations", REGION, Some(body(first_name)))
                .await;
            assert_eq!(
                replay.status, 200,
                "case {case}: expected a retry of the same resource to succeed, got {} / {}",
                replay.status, replay.body
            );
            assert_eq!(
                replay.field("EventIntegrationArn"),
                first.field("EventIntegrationArn"),
                "case {case}: expected the ARN the first call minted, got {:?}",
                replay.field("EventIntegrationArn")
            );
        }
    }
}

#[tokio::test]
async fn an_application_token_replayed_against_another_identity_is_refused() {
    // An application is identified by its (`Namespace`, `Name`) PAIR, so the rows differ
    // in WHICH part of that pair the replay changes, and in the form and length of each
    // (`Name` is `len 1..255`, `Namespace` `len 1..211`).
    let identities: [(Identity<'_>, Identity<'_>); 4] = [
        (("ns", "first"), ("ns", "second")),
        (("ns", "same-name"), ("other-ns", "same-name")),
        (("ns", "first"), ("other-ns", "second")),
        (("ns", "a"), (&"s".repeat(211), &"n".repeat(255))),
    ];

    for token in tokens() {
        for ((first_ns, first_name), (second_ns, second_name)) in identities {
            let case = format!(
                "token len {} / {first_ns:?}+{first_name:?} -> {second_ns:?}+{second_name:?}",
                token.len()
            );
            let emulator = Emulator::new();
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
                    Some(body(first_ns, first_name)),
                )
                .await;
            assert_eq!(
                first.status, 200,
                "case {case}: expected the first create to succeed, got {} / {}",
                first.status, first.body
            );

            let crossed = emulator
                .send(
                    "POST",
                    "/applications",
                    REGION,
                    Some(body(second_ns, second_name)),
                )
                .await;
            assert_refused_as_another_resource(&case, &crossed, &[second_ns, second_name]);

            let page = listed(&emulator, "/applications", "Applications").await;
            let identities_now: Vec<(String, String)> = page
                .iter()
                .map(|item| {
                    (
                        item.get("Namespace")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        item.get("Name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect();
            assert_eq!(
                identities_now,
                vec![(first_ns.to_string(), first_name.to_string())],
                "case {case}: expected only the application the token minted, got \
                 {identities_now:?}"
            );

            let replay = emulator
                .send(
                    "POST",
                    "/applications",
                    REGION,
                    Some(body(first_ns, first_name)),
                )
                .await;
            assert_eq!(
                replay.status, 200,
                "case {case}: expected a retry of the same resource to succeed, got {} / {}",
                replay.status, replay.body
            );
            assert_eq!(
                replay.field("Id"),
                first.field("Id"),
                "case {case}: expected the Id the first call minted, got {:?}",
                replay.field("Id")
            );
        }
    }
}

#[tokio::test]
async fn a_token_from_another_resource_never_stands_in_for_the_requests_own_checks() {
    // A replay that is not a retry is refused on its own terms, so the members of the
    // request it carries are still judged: whatever else is wrong with the body, the
    // call is never answered 200 with a resource the caller did not name. Rows differ in
    // what ELSE the second body gets wrong — an unresolvable `KmsKey`, a `SourceURI`
    // naming an S3 prefix rather than a bucket, both at once, and nothing at all.
    let unresolvable_key = format!(
        "arn:aws:kms:{REGION}:{account}:key/00000000-0000-4000-8000-000000000000",
        account = engine::EMULATOR_ACCOUNT_ID
    );
    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;

    let first = emulator
        .send(
            "POST",
            "/dataIntegrations",
            REGION,
            Some(json!({ "Name": "minted", "KmsKey": kms_key, "ClientToken": "t" })),
        )
        .await;
    assert_eq!(
        first.status, 200,
        "the first create must succeed, got {} / {}",
        first.status, first.body
    );

    let cases: [(&str, Value); 4] = [
        (
            "unresolvable KmsKey",
            json!({ "Name": "bad-key", "KmsKey": unresolvable_key, "ClientToken": "t" }),
        ),
        (
            "SourceURI naming a prefix",
            json!({
                "Name": "bad-source",
                "KmsKey": kms_key,
                "SourceURI": "s3://bucket/prefix",
                "ClientToken": "t",
            }),
        ),
        (
            "both",
            json!({
                "Name": "bad-both",
                "KmsKey": unresolvable_key,
                "SourceURI": "s3://bucket/prefix",
                "ClientToken": "t",
            }),
        ),
        (
            "nothing else wrong",
            json!({ "Name": "well-formed", "KmsKey": kms_key, "ClientToken": "t" }),
        ),
    ];

    for (case, body) in cases {
        let reply = emulator
            .send("POST", "/dataIntegrations", REGION, Some(body))
            .await;
        assert_eq!(
            reply.status, 400,
            "case {case}: expected HTTP 400, got {} / {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_type, "InvalidRequestException",
            "case {case}: expected InvalidRequestException, got {:?}",
            reply.error_type
        );
    }

    let names_now = listed_names(&emulator, "/dataIntegrations", "DataIntegrations").await;
    assert_eq!(
        names_now,
        vec!["minted".to_string()],
        "expected only the integration the token minted, got {names_now:?}"
    );
}
