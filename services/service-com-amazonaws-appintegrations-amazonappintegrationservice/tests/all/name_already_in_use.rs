// SPDX-License-Identifier: CC0-1.0

//! One breach of a name-uniqueness invariant, one answer — whichever operation breaks it.
//!
//! RULE: an application is identified by its (`Namespace`, `Name`) pair and a data
//! integration by its `Name`, so the create that would take an identity a resource
//! already holds and the update that would RENAME a resource onto one answer the same
//! refusal: the same sentence, and — where both operations model the same error — the
//! same status and error code too.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts (see `harness.rs`), and only the HTTP status, the `x-amzn-errortype` header
//! and the JSON body are inspected. The rows differ along what the rule generalises
//! over: the form and length of the name and the namespace, and which of the two
//! operations breaks the invariant.

use serde_json::{json, Value};

use super::applications::{assert_refused_as_name_in_use, NAME_ALREADY_IN_USE};
use super::harness::{encode_label, Emulator, Reply, REGION};

/// `ApplicationName` is `len 1..255` with pattern `^[a-zA-Z0-9\/\._ \-]+$` and
/// `ApplicationNamespace` is `len 1..211` with pattern `^[a-zA-Z0-9\/\._\-]+$`
/// (`smithy_query(query="operation", operation="CreateApplication")`).
const APPLICATION_NAME_MAX: usize = 255;
const APPLICATION_NAMESPACE_MAX: usize = 211;

/// `Name` on a DataIntegration is `len 1..255`, pattern `^[a-zA-Z0-9\/\._\-]+$`
/// (`smithy_query(query="operation", operation="CreateDataIntegration")`).
const DATA_INTEGRATION_NAME_MAX: usize = 255;

/// The (`Namespace`, `Name`) pairs the application rows run over: both published name
/// bounds, and the punctuation each pattern admits.
fn application_pairs() -> Vec<(&'static str, String, String)> {
    vec![
        (
            "the shortest legal pair",
            "n".to_string(),
            "a".to_string(),
        ),
        (
            "both members at the published maximum",
            "s".repeat(APPLICATION_NAMESPACE_MAX),
            "n".repeat(APPLICATION_NAME_MAX),
        ),
        (
            "the punctuation each pattern admits",
            "name.space/with_-parts".to_string(),
            "a name/with._ -punctuation".to_string(),
        ),
        ("digits only", "0".to_string(), "12345".to_string()),
    ]
}

/// The names the data-integration rows run over: the published bounds and the
/// punctuation the pattern admits.
fn data_integration_names() -> Vec<(&'static str, String)> {
    vec![
        ("the shortest legal name", "d".to_string()),
        (
            "a name at the published maximum",
            "n".repeat(DATA_INTEGRATION_NAME_MAX),
        ),
        (
            "the punctuation the pattern admits",
            "integration.one/two_three-four".to_string(),
        ),
    ]
}

async fn create_application(emulator: &Emulator, body: Value) -> Reply {
    emulator
        .send("POST", "/applications", REGION, Some(body))
        .await
}

async fn get_application(emulator: &Emulator, identifier: &str) -> Reply {
    emulator
        .send(
            "GET",
            &format!("/applications/{}", encode_label(identifier)),
            REGION,
            None,
        )
        .await
}

async fn update_application(emulator: &Emulator, identifier: &str, body: Value) -> Reply {
    emulator
        .send(
            "PATCH",
            &format!("/applications/{}", encode_label(identifier)),
            REGION,
            Some(body),
        )
        .await
}

async fn create_data_integration(emulator: &Emulator, body: Value) -> Reply {
    emulator
        .send("POST", "/dataIntegrations", REGION, Some(body))
        .await
}

async fn update_data_integration(emulator: &Emulator, identifier: &str, body: Value) -> Reply {
    emulator
        .send(
            "PATCH",
            &format!("/dataIntegrations/{}", encode_label(identifier)),
            REGION,
            Some(body),
        )
        .await
}

/// A create body for the application `(namespace, name)`.
fn application_body(namespace: &str, name: &str) -> Value {
    json!({
        "Name": name,
        "Namespace": namespace,
        "ApplicationSourceConfig": {
            "ExternalUrlConfig": { "AccessUrl": "https://example.com/app" }
        },
    })
}

/// The status, error code and message of one refusal — everything a client branches on.
type Refusal = (u16, String, Option<String>);

fn refusal(reply: &Reply) -> Refusal {
    (reply.status, reply.error_type.clone(), reply.message())
}

#[tokio::test]
async fn a_taken_application_pair_is_refused_identically_by_the_create_and_by_a_rename() {
    for (label, namespace, name) in application_pairs() {
        let emulator = Emulator::new();

        let holder = create_application(&emulator, application_body(&namespace, &name)).await;
        assert_eq!(
            holder.status, 200,
            "case {label:?}: the application holding the pair must exist, got {} / {}",
            holder.status, holder.body
        );

        // A second create of the same pair, and a rename of another application onto it,
        // break ONE invariant: whichever call made the breach, the answer is the same.
        let created_again =
            create_application(&emulator, application_body(&namespace, &name)).await;

        let subject = create_application(
            &emulator,
            application_body(&namespace, "the application being renamed"),
        )
        .await;
        let subject_id = subject.string("Id").expect("the create reported an Id");
        let renamed = update_application(&emulator, &subject_id, json!({ "Name": name })).await;

        assert_refused_as_name_in_use(label, &created_again);
        assert_eq!(
            refusal(&renamed),
            refusal(&created_again),
            "case {label:?}: the rename must answer the create's refusal, got {} / {:?} with \
             body {}",
            renamed.status,
            renamed.error_type,
            renamed.body
        );

        // The refused rename persisted nothing: the subject still carries the name it was
        // created with, and the holder of the pair is untouched.
        let fetched = get_application(&emulator, &subject_id).await;
        assert_eq!(
            fetched.string("Name").as_deref(),
            Some("the application being renamed"),
            "case {label:?}: a refused rename must leave the stored Name, got {:?}",
            fetched.field("Name")
        );
        let holder_id = holder.string("Id").expect("the create reported an Id");
        let held = get_application(&emulator, &holder_id).await;
        assert_eq!(
            held.string("Name").as_deref(),
            Some(name.as_str()),
            "case {label:?}: the holder of the pair must be untouched, got {:?}",
            held.field("Name")
        );
    }
}

#[tokio::test]
async fn the_application_name_in_use_refusal_carries_nothing_from_the_request() {
    // Rows that differ in every value a message could have interpolated must be
    // indistinguishable: the sentence names neither the application nor the namespace.
    let emulator = Emulator::new();
    let mut answers: Vec<(&'static str, Refusal)> = Vec::new();

    for (label, namespace, name) in application_pairs() {
        let holder = create_application(&emulator, application_body(&namespace, &name)).await;
        assert_eq!(
            holder.status, 200,
            "case {label:?}: the application holding the pair must exist, got {} / {}",
            holder.status, holder.body
        );
        let subject = create_application(
            &emulator,
            application_body(&namespace, "renamed onto the taken pair"),
        )
        .await;
        let subject_id = subject.string("Id").expect("the create reported an Id");

        answers.push((
            label,
            refusal(&create_application(&emulator, application_body(&namespace, &name)).await),
        ));
        answers.push((
            label,
            refusal(&update_application(&emulator, &subject_id, json!({ "Name": name })).await),
        ));
    }

    let (first_label, first) = answers.first().expect("the table has rows").clone();
    for (label, answer) in &answers {
        assert_eq!(
            answer, &first,
            "case {label:?}: every name-in-use refusal must read exactly as the one for case \
             {first_label:?} ({first:?}), got {answer:?}"
        );
    }
    assert_eq!(
        first.2.as_deref(),
        Some(NAME_ALREADY_IN_USE),
        "case {first_label:?}: expected {NAME_ALREADY_IN_USE:?}, got {:?}",
        first.2
    );
}

#[tokio::test]
async fn a_data_integration_rename_onto_a_taken_name_answers_the_create_s_sentence() {
    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;

    for (label, name) in data_integration_names() {
        let holder =
            create_data_integration(&emulator, json!({ "Name": name, "KmsKey": kms_key })).await;
        assert_eq!(
            holder.status, 200,
            "case {label:?}: the integration holding the name must exist, got {} / {}",
            holder.status, holder.body
        );

        let subject_name = format!("subject-{}", name.len());
        let subject = create_data_integration(
            &emulator,
            json!({ "Name": subject_name, "KmsKey": kms_key }),
        )
        .await;
        let subject_id = subject.string("Id").expect("the create reported an Id");

        let created_again =
            create_data_integration(&emulator, json!({ "Name": name, "KmsKey": kms_key })).await;
        let renamed = update_data_integration(&emulator, &subject_id, json!({ "Name": name })).await;

        // Here the name IS the identity the caller addresses the resource by, so the
        // sentence carries it — and both operations answer that one sentence. The error
        // each reports it as is the one its own model declares: the create models the
        // duplicate-resource error (HTTP 409), the update does not and reports the
        // invalid-request one (HTTP 400).
        let expected = format!("A data integration named {name} already exists.");
        assert_eq!(
            refusal(&created_again),
            (
                409,
                "DuplicateResourceException".to_string(),
                Some(expected.clone())
            ),
            "case {label:?}: expected the create's duplicate refusal, got {} / {:?} with body {}",
            created_again.status,
            created_again.error_type,
            created_again.body
        );
        assert_eq!(
            refusal(&renamed),
            (
                400,
                "InvalidRequestException".to_string(),
                Some(expected.clone())
            ),
            "case {label:?}: expected the rename to answer {expected:?} as an \
             InvalidRequestException, got {} / {:?} with body {}",
            renamed.status,
            renamed.error_type,
            renamed.body
        );
    }
}
