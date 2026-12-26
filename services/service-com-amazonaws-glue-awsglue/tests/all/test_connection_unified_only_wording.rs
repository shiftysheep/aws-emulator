// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the WORDING `TestConnection` refuses a connection outside the
//! unified surface with, beside the other sentences the same operation refuses with.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! RULE under test: a refusal's message is AWS's own sentence for that error class — its fixed
//! text verbatim, with only the names, ids and limits the request or the state supplies. The
//! restriction on which connections this operation can test is one such class: the service
//! states that it serves the UNIFIED connections alone, in the service's modelled
//! `ValidationException`, and echoes nothing of the request back — neither the
//! `ConnectionType` the call was asked to test nor the name a stored connection carries. The two
//! request forms carry the service's own sentence for EACH: the inline definition names the
//! operation the restriction is on, and a request that named a STORED connection states the
//! restriction on "this operation" once that connection has been found. The message is the only
//! thing that tells the two forms apart on the wire, so neither form may read the other's.
//!
//! The rows below span what the rule generalises over: every legacy `ConnectionType` the
//! model declares, the two forms a definition arrives in, the catalog named explicitly or left
//! to default, and the name the stored connection carries — none of which reaches the sentence.
//! The recorded cases (an inline JDBC definition, and a stored JDBC connection) are one row
//! each.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{messages, LEGACY_CONNECTION_TYPES};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok, ACCOUNT_ID};

/// AWS's own sentence for an INLINE definition of a kind this operation does not test,
/// spelled out here rather than read from the service's own constant: what the rule requires
/// is this exact text on the wire, so the expectation may not be the very value under test. It
/// has no variable part — the sentence names the operation and the kind of connection it DOES
/// serve.
const UNSUPPORTED_SENTENCE: &str = "TestConnection is only supported for the Unified Connections";

/// AWS's own sentence for the same restriction met by a request that named a STORED connection,
/// spelled out here for the same reason. It has no variable part either — the sentence states
/// the restriction on "this operation" and carries nothing of the connection it found.
const BY_NAME_UNSUPPORTED_SENTENCE: &str =
    "This operation is only supported for the Unified Connections";

/// The legacy connection kinds a `CreateConnection` admits with the JDBC-shaped properties
/// below, so a stored definition of each can be addressed by name. The rest of
/// [`LEGACY_CONNECTION_TYPES`] is covered inline.
const STORABLE_LEGACY_TYPES: [&str; 3] = ["JDBC", "MONGODB", "NETWORK"];

/// The properties a stored legacy connection carries, as `ConnectionInput`'s documentation
/// lists them for a JDBC-shaped kind: "All of (`HOST`, `PORT`, `JDBC_ENGINE`) or
/// `JDBC_CONNECTION_URL`" and "All of (`USERNAME`, `PASSWORD`) or `SECRET_ID`".
fn jdbc_properties() -> Value {
    json!({
        "JDBC_CONNECTION_URL": "jdbc:postgresql://warehouse.example.internal:5432/analytics",
        "USERNAME": "analytics",
        "PASSWORD": "a-password",
    })
}

/// Register one connection of `connection_type` under `name`.
async fn given_connection(router: &MultiServiceRouter, name: &str, connection_type: &str) {
    ok(
        router,
        "CreateConnection",
        &json!({
            "ConnectionInput": {
                "Name": name,
                "ConnectionType": connection_type,
                "ConnectionProperties": jdbc_properties(),
            },
        }),
    )
    .await;
}

/// The message of one `TestConnection` that must be the unsupported-type refusal: the status
/// and the error class are asserted here, so each row only states the sentence it expects.
async fn refusal_message(case: &str, router: &MultiServiceRouter, body: &Value) -> String {
    let (status, answer) = call(router, "TestConnection", body).await;
    assert_eq!(
        status, 400,
        "case {case}: expected 400, got {status} with {answer}"
    );
    assert!(
        error_code(&answer).contains("ValidationException"),
        "case {case}: expected ValidationException, got {answer}"
    );
    error_message(&answer)
}

/// An INLINE definition of a kind outside the unified surface earns AWS's sentence, byte for
/// byte — whatever else the definition carried and whatever catalog the request addressed.
#[tokio::test]
async fn an_inline_definition_is_refused_naming_its_connection_type() {
    let router = emulator();

    for connection_type in LEGACY_CONNECTION_TYPES {
        let expected = UNSUPPORTED_SENTENCE.to_string();
        let case = format!("inline {connection_type}");
        let actual = refusal_message(
            &case,
            &router,
            &json!({
                "TestConnectionInput": {
                    "ConnectionType": connection_type,
                    "ConnectionProperties": jdbc_properties(),
                },
            }),
        )
        .await;
        assert_eq!(
            actual, expected,
            "case {case}: expected {expected:?}, got {actual:?}"
        );

        // The catalog the request addresses is no part of the sentence.
        let case = format!("inline {connection_type} in the named catalog");
        let actual = refusal_message(
            &case,
            &router,
            &json!({
                "CatalogId": ACCOUNT_ID,
                "TestConnectionInput": {
                    "ConnectionType": connection_type,
                    "ConnectionProperties": jdbc_properties(),
                },
            }),
        )
        .await;
        assert_eq!(
            actual, expected,
            "case {case}: expected {expected:?}, got {actual:?}"
        );

        // An inline definition carrying no properties at all reaches the same restriction,
        // which is read off the kind alone.
        let case = format!("inline {connection_type} with no properties");
        let actual = refusal_message(
            &case,
            &router,
            &json!({
                "TestConnectionInput": {
                    "ConnectionType": connection_type,
                    "ConnectionProperties": {},
                },
            }),
        )
        .await;
        assert_eq!(
            actual, expected,
            "case {case}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// A STORED connection of a kind outside the unified surface earns the sentence AWS words for
/// THAT request form — whatever name it is stored under and whatever catalog the request
/// addressed.
#[tokio::test]
async fn a_stored_connection_is_refused_naming_its_connection_type() {
    let router = emulator();

    for connection_type in STORABLE_LEGACY_TYPES {
        let expected = BY_NAME_UNSUPPORTED_SENTENCE.to_string();
        for name in [
            format!("stored-{connection_type}"),
            format!(
                "a-much-longer-{}-connection-name",
                connection_type.to_lowercase()
            ),
        ] {
            given_connection(&router, &name, connection_type).await;
            let case = format!("stored {connection_type} as {name}");
            let actual = refusal_message(&case, &router, &json!({ "ConnectionName": &name })).await;
            assert_eq!(
                actual, expected,
                "case {case}: expected {expected:?}, got {actual:?}"
            );
            assert!(
                !actual.contains(&name),
                "case {case}: the sentence carries nothing of the request, got {actual:?}"
            );

            let case = format!("stored {connection_type} as {name} in the named catalog");
            let actual = refusal_message(
                &case,
                &router,
                &json!({ "ConnectionName": &name, "CatalogId": ACCOUNT_ID }),
            )
            .await;
            assert_eq!(
                actual, expected,
                "case {case}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

/// Each request form states the service's own sentence for it, and neither carries anything of
/// the request: the inline form names the restricted operation first, and the by-name form
/// states the restriction on "this operation" once the named connection has been found.
#[tokio::test]
async fn each_request_form_states_the_sentence_aws_words_for_it() {
    let router = emulator();
    given_connection(&router, "stored-mongodb", "MONGODB").await;
    given_connection(&router, "stored-jdbc", "JDBC").await;
    given_connection(&router, "stored-network", "NETWORK").await;

    // The operation the restriction is a restriction on, as the model names it
    // (`smithy_query(query="operation",operation="TestConnection")`).
    const OPERATION: &str = "TestConnection";

    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "an inline SFTP definition",
            "SFTP",
            json!({
                "TestConnectionInput": {
                    "ConnectionType": "SFTP",
                    "ConnectionProperties": jdbc_properties(),
                },
            }),
            UNSUPPORTED_SENTENCE,
        ),
        (
            "an inline KAFKA definition",
            "KAFKA",
            json!({
                "TestConnectionInput": {
                    "ConnectionType": "KAFKA",
                    "ConnectionProperties": jdbc_properties(),
                },
            }),
            UNSUPPORTED_SENTENCE,
        ),
        (
            "an inline CUSTOM definition in the named catalog",
            "CUSTOM",
            json!({
                "CatalogId": ACCOUNT_ID,
                "TestConnectionInput": {
                    "ConnectionType": "CUSTOM",
                    "ConnectionProperties": jdbc_properties(),
                },
            }),
            UNSUPPORTED_SENTENCE,
        ),
        (
            "a stored MONGODB connection",
            "MONGODB",
            json!({ "ConnectionName": "stored-mongodb" }),
            BY_NAME_UNSUPPORTED_SENTENCE,
        ),
        (
            "a stored JDBC connection",
            "JDBC",
            json!({ "ConnectionName": "stored-jdbc" }),
            BY_NAME_UNSUPPORTED_SENTENCE,
        ),
        (
            "a stored NETWORK connection in the named catalog",
            "NETWORK",
            json!({ "ConnectionName": "stored-network", "CatalogId": ACCOUNT_ID }),
            BY_NAME_UNSUPPORTED_SENTENCE,
        ),
    ];
    for (case, connection_type, body, expected) in rows {
        let actual = refusal_message(case, &router, &body).await;
        assert_eq!(
            actual, expected,
            "case {case}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            !actual.contains(connection_type),
            "case {case}: the sentence carries nothing of the request, got {actual:?}"
        );
        assert!(
            actual.ends_with(" is only supported for the Unified Connections"),
            "case {case}: the sentence names the kind of connection the operation DOES serve, \
             got {actual:?}"
        );
    }
    assert!(
        UNSUPPORTED_SENTENCE.starts_with(&format!("{OPERATION} ")),
        "the inline form's sentence names the restricted operation first, got \
         {UNSUPPORTED_SENTENCE:?}"
    );

    // The service states each sentence in exactly one place, which is what the handler's two
    // branches read, and the two places hold two DIFFERENT sentences, so correcting either can
    // never overwrite the other.
    assert_eq!(
        messages::TEST_CONNECTION_ONLY_FOR_UNIFIED_CONNECTIONS, UNSUPPORTED_SENTENCE,
        "the crate's inline-form constant must carry AWS's sentence, got {:?}",
        messages::TEST_CONNECTION_ONLY_FOR_UNIFIED_CONNECTIONS
    );
    assert_eq!(
        messages::TEST_CONNECTION_BY_NAME_ONLY_FOR_UNIFIED_CONNECTIONS, BY_NAME_UNSUPPORTED_SENTENCE,
        "and the by-name form's own, got {:?}",
        messages::TEST_CONNECTION_BY_NAME_ONLY_FOR_UNIFIED_CONNECTIONS
    );
    assert_ne!(
        messages::TEST_CONNECTION_ONLY_FOR_UNIFIED_CONNECTIONS,
        messages::TEST_CONNECTION_BY_NAME_ONLY_FOR_UNIFIED_CONNECTIONS,
        "the two request forms must not share one sentence"
    );
}

/// The restriction's sentence is its OWN, not one of the other `TestConnection` refusals
/// reworded: a caller that branches on the message has to be able to tell them apart.
#[tokio::test]
async fn the_unsupported_type_sentence_differs_from_the_operations_other_refusals() {
    let router = emulator();
    given_connection(&router, "stored-jdbc", "JDBC").await;

    let stored_restriction =
        refusal_message("stored JDBC", &router, &json!({ "ConnectionName": "stored-jdbc" })).await;
    let inline_restriction = refusal_message(
        "inline JDBC",
        &router,
        &json!({
            "TestConnectionInput": {
                "ConnectionType": "JDBC",
                "ConnectionProperties": jdbc_properties(),
            },
        }),
    )
    .await;
    assert_eq!(
        stored_restriction, BY_NAME_UNSUPPORTED_SENTENCE,
        "a request that named a stored connection earns that form's own sentence, got \
         {stored_restriction:?}"
    );
    assert_eq!(
        inline_restriction, UNSUPPORTED_SENTENCE,
        "case inline JDBC: expected {UNSUPPORTED_SENTENCE:?}, got {inline_restriction:?}"
    );
    assert_ne!(
        stored_restriction, inline_restriction,
        "the two request forms carry the service's own sentence for each, got \
         {stored_restriction:?} and {inline_restriction:?}"
    );

    // A unified definition missing the credentials its authentication type needs, the report
    // that a complete definition reached no data source, and the miss of a name the catalog
    // holds nothing under: the other three sentences this operation words.
    let others = [
        (
            "a missing credentials member",
            json!({
                "TestConnectionInput": {
                    "ConnectionType": "SALESFORCE",
                    "ConnectionProperties": {},
                    "AuthenticationConfiguration": { "AuthenticationType": "OAUTH2" },
                },
            }),
            Some(messages::authentication_member_required_for_type(
                "OAuth2Properties",
                "OAUTH2",
            )),
        ),
        (
            "a complete unified definition",
            json!({
                "TestConnectionInput": {
                    "ConnectionType": "SALESFORCE",
                    "ConnectionProperties": {},
                },
            }),
            None,
        ),
        (
            "a name the catalog holds nothing under",
            json!({ "ConnectionName": "absent-connection" }),
            None,
        ),
    ];

    for (case, body, expected_message) in others {
        let (status, answer) = call(&router, "TestConnection", &body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {answer}"
        );
        let other = error_message(&answer);
        assert_ne!(
            other, inline_restriction,
            "case {case}: must not carry the inline form's unsupported-type sentence, got {answer}"
        );
        assert_ne!(
            other, stored_restriction,
            "case {case}: must not carry the stored form's unsupported-type sentence, got {answer}"
        );
        if let Some(expected_message) = expected_message {
            assert_eq!(
                other, expected_message,
                "case {case}: expected {expected_message:?}, got {other:?}"
            );
        }
    }
}

/// The refused test is REPORTING only: the stored definition it read is unchanged
/// afterwards, so what a later caller sees does not depend on whether a test was asked for.
#[tokio::test]
async fn a_refused_test_leaves_the_stored_connection_as_it_was() {
    let router = emulator();
    given_connection(&router, "stored-jdbc", "JDBC").await;

    let expected = BY_NAME_UNSUPPORTED_SENTENCE.to_string();
    let before = ok(&router, "GetConnection", &json!({ "Name": "stored-jdbc" })).await;
    for attempt in 0..3 {
        let case = format!("attempt {attempt}");
        let actual =
            refusal_message(&case, &router, &json!({ "ConnectionName": "stored-jdbc" })).await;
        assert_eq!(
            actual, expected,
            "case {case}: expected {expected:?}, got {actual:?}"
        );
    }
    let after = ok(&router, "GetConnection", &json!({ "Name": "stored-jdbc" })).await;
    assert_eq!(
        after, before,
        "the refused tests must leave the stored connection unchanged, got {after} after \
         {before}"
    );
}
