// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ERROR CLASS and WORDING `TestConnection` refuses a connection
//! outside the unified surface with, beside the other sentences the same operation refuses with.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! RULE under test: a refusal's error class and message are AWS's own for that error class —
//! its fixed text verbatim, with only the names, ids, types and limits the request or the state
//! supplies. The restriction on which connections this operation can test is reported by the
//! REQUEST FORM that named the connection, because that is what decides whether anything the
//! request carried is at fault:
//!
//! * an INLINE definition states the kind as a value of the request, so the kind the operation
//!   does not serve is refused as invalid INPUT, in a sentence that names the `ConnectionType`
//!   the request stated;
//! * a request that named a STORED connection carried no such value — the connection it named
//!   exists and the kind is the record's — so it is answered the service's `ValidationException`
//!   restricting the operation itself, in a sentence carrying nothing of the request or of the
//!   record.
//!
//! The message is the only thing that tells the two forms apart on the wire, so neither form may
//! read the other's.
//!
//! The rows below span what the rule generalises over: every legacy `ConnectionType` the model
//! declares, the two forms a definition arrives in, the properties a definition carries, the
//! catalog named explicitly or left to default, and the name a stored connection carries — of
//! which only the inline form's stated `ConnectionType` reaches a sentence. The recorded cases
//! (an inline JDBC definition, and a stored JDBC connection) are one row each.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{messages, LEGACY_CONNECTION_TYPES};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok, ACCOUNT_ID};

/// AWS's own sentence for an INLINE definition of a kind this operation does not test, spelled
/// out here rather than read from the service's own helper: what the rule requires is this exact
/// text on the wire, so the expectation may not be the very value under test. Its one variable
/// part is the `ConnectionType` the request stated.
fn unsupported_sentence(connection_type: &str) -> String {
    format!("TestConnection is not supported for the ConnectionType: {connection_type}")
}

/// AWS's own sentence for the same restriction met by a request that named a STORED connection,
/// spelled out here for the same reason. It has no variable part — the sentence states the
/// restriction on "this operation" and carries nothing of the connection it found.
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

/// The message of one `TestConnection` that must be refused with `expected_code`: the status and
/// the error class are asserted here, so each row only states the sentence it expects.
async fn refusal_message(
    case: &str,
    router: &MultiServiceRouter,
    expected_code: &str,
    body: &Value,
) -> String {
    let (status, answer) = call(router, "TestConnection", body).await;
    assert_eq!(
        status, 400,
        "case {case}: expected 400, got {status} with {answer}"
    );
    assert!(
        error_code(&answer).contains(expected_code),
        "case {case}: expected {expected_code}, got {answer}"
    );
    error_message(&answer)
}

/// An INLINE definition of a kind outside the unified surface earns AWS's sentence, byte for
/// byte, naming the kind the request asked for — whatever else the definition carried and
/// whatever catalog the request addressed.
#[tokio::test]
async fn an_inline_definition_is_refused_naming_its_connection_type() {
    let router = emulator();

    for connection_type in LEGACY_CONNECTION_TYPES {
        let expected = unsupported_sentence(connection_type);
        let case = format!("inline {connection_type}");
        let actual = refusal_message(
            &case,
            &router,
            "InvalidInputException",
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
            "InvalidInputException",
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
            "InvalidInputException",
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

/// The kind the inline form's sentence names is the one the REQUEST stated, not one the catalog
/// holds: with a stored connection of a different legacy kind present under a name the request
/// does not use, every inline kind still earns its own sentence.
#[tokio::test]
async fn the_inline_sentence_names_the_kind_the_request_stated() {
    let router = emulator();
    given_connection(&router, "stored-mongodb", "MONGODB").await;

    for connection_type in LEGACY_CONNECTION_TYPES {
        let case = format!("inline {connection_type} beside a stored MONGODB connection");
        let actual = refusal_message(
            &case,
            &router,
            "InvalidInputException",
            &json!({
                "TestConnectionInput": {
                    "ConnectionType": connection_type,
                    "ConnectionProperties": jdbc_properties(),
                },
            }),
        )
        .await;
        let expected = unsupported_sentence(connection_type);
        assert_eq!(
            actual, expected,
            "case {case}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            actual.ends_with(connection_type),
            "case {case}: the sentence ends with the kind the request stated, got {actual:?}"
        );
        assert!(
            !actual.contains("stored-mongodb"),
            "case {case}: the sentence carries nothing of the catalog, got {actual:?}"
        );
    }
}

/// A STORED connection of a kind outside the unified surface earns the sentence AWS words for
/// THAT request form — whatever name it is stored under and whatever catalog the request
/// addressed.
#[tokio::test]
async fn a_stored_connection_is_refused_as_a_restriction_on_the_operation() {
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
            let actual = refusal_message(
                &case,
                &router,
                "ValidationException",
                &json!({ "ConnectionName": &name }),
            )
            .await;
            assert_eq!(
                actual, expected,
                "case {case}: expected {expected:?}, got {actual:?}"
            );
            assert!(
                !actual.contains(&name) && !actual.contains(connection_type),
                "case {case}: the sentence carries nothing of the request or the record, got \
                 {actual:?}"
            );

            let case = format!("stored {connection_type} as {name} in the named catalog");
            let actual = refusal_message(
                &case,
                &router,
                "ValidationException",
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

/// Each request form states the service's own refusal for it, and only the inline form's carries
/// anything of the request: the inline form names the `ConnectionType` it was asked for, and the
/// by-name form states the restriction on "this operation" once the named connection has been
/// found.
#[tokio::test]
async fn each_request_form_states_the_refusal_aws_words_for_it() {
    let router = emulator();
    given_connection(&router, "stored-mongodb", "MONGODB").await;
    given_connection(&router, "stored-jdbc", "JDBC").await;
    given_connection(&router, "stored-network", "NETWORK").await;

    // (case, the kind under test, the request, the class and the sentence it earns).
    let rows: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            "an inline SFTP definition",
            "SFTP",
            json!({
                "TestConnectionInput": {
                    "ConnectionType": "SFTP",
                    "ConnectionProperties": jdbc_properties(),
                },
            }),
            "InvalidInputException",
            unsupported_sentence("SFTP"),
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
            "InvalidInputException",
            unsupported_sentence("KAFKA"),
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
            "InvalidInputException",
            unsupported_sentence("CUSTOM"),
        ),
        (
            "a stored MONGODB connection",
            "MONGODB",
            json!({ "ConnectionName": "stored-mongodb" }),
            "ValidationException",
            BY_NAME_UNSUPPORTED_SENTENCE.to_string(),
        ),
        (
            "a stored JDBC connection",
            "JDBC",
            json!({ "ConnectionName": "stored-jdbc" }),
            "ValidationException",
            BY_NAME_UNSUPPORTED_SENTENCE.to_string(),
        ),
        (
            "a stored NETWORK connection in the named catalog",
            "NETWORK",
            json!({ "ConnectionName": "stored-network", "CatalogId": ACCOUNT_ID }),
            "ValidationException",
            BY_NAME_UNSUPPORTED_SENTENCE.to_string(),
        ),
    ];
    for (case, connection_type, body, expected_code, expected) in rows {
        let actual = refusal_message(case, &router, expected_code, &body).await;
        assert_eq!(
            actual, expected,
            "case {case}: expected {expected:?}, got {actual:?}"
        );
        if expected_code == "ValidationException" {
            assert!(
                !actual.contains(connection_type),
                "case {case}: the by-name sentence carries nothing of the record, got {actual:?}"
            );
        }
    }

    // The service states the inline form's sentence in exactly one place, which is what the
    // handler renders, and it is NOT the by-name form's, so correcting either can never
    // overwrite the other.
    assert_eq!(
        messages::test_connection_unsupported_connection_type("JDBC"),
        unsupported_sentence("JDBC"),
        "the crate's inline-form template must carry AWS's sentence, got {:?}",
        messages::test_connection_unsupported_connection_type("JDBC")
    );
    assert_eq!(
        messages::TEST_CONNECTION_BY_NAME_ONLY_FOR_UNIFIED_CONNECTIONS, BY_NAME_UNSUPPORTED_SENTENCE,
        "and the by-name form's own, got {:?}",
        messages::TEST_CONNECTION_BY_NAME_ONLY_FOR_UNIFIED_CONNECTIONS
    );
    assert_ne!(
        messages::test_connection_unsupported_connection_type("JDBC"),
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

    let stored_restriction = refusal_message(
        "stored JDBC",
        &router,
        "ValidationException",
        &json!({ "ConnectionName": "stored-jdbc" }),
    )
    .await;
    let inline_restriction = refusal_message(
        "inline JDBC",
        &router,
        "InvalidInputException",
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
    let expected = unsupported_sentence("JDBC");
    assert_eq!(
        inline_restriction, expected,
        "case inline JDBC: expected {expected:?}, got {inline_restriction:?}"
    );
    assert_ne!(
        stored_restriction, inline_restriction,
        "the two request forms carry the service's own refusal for each, got \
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
        let actual = refusal_message(
            &case,
            &router,
            "ValidationException",
            &json!({ "ConnectionName": "stored-jdbc" }),
        )
        .await;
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
