// SPDX-License-Identifier: CC0-1.0

//! One predicate per resource decides which identities collide, so the create and the
//! rename can never admit different sets of them.
//!
//! RULE: an application is identified by its (`Namespace`, `Name`) pair and a data
//! integration by its `Name`, and exactly one test of that identity is applied wherever a
//! request could breach it — the create, which competes with every stored resource, and
//! the rename, which competes with every stored resource BUT the one it is renaming. So
//! for any identity, the create that would take it and the rename that would move a
//! resource onto it agree: either both are admitted or both are refused, and the
//! refusal's status, `x-amzn-errortype` and message are each operation's modelled answer
//! to that one breach.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts (see `harness.rs`), and only the HTTP status, the `x-amzn-errortype` header and
//! the JSON body are inspected. The rows differ along what the predicate generalises
//! over: the form and length of the name and the namespace, whether the identity is held
//! by another resource, by the resource itself or by nobody, and — for an application —
//! which namespace scopes it.

use serde_json::json;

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

/// A namespace no row's identity lives in, used to show the application predicate is
/// scoped by the namespace for the create and for the rename alike.
const OTHER_NAMESPACE: &str = "another.name_space-1";

/// The (`Namespace`, `Name`) pairs the application rows run over: both published member
/// bounds, the punctuation each pattern admits, and digits alone.
fn application_identities() -> Vec<(&'static str, String, String)> {
    vec![
        ("the shortest legal pair", "n".to_string(), "a".to_string()),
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

/// The names the data-integration rows run over: the published bounds, the punctuation
/// the pattern admits and a mixed-case name.
fn data_integration_identities() -> Vec<(&'static str, String)> {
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
        ("mixed case", "MixedCaseIntegration".to_string()),
    ]
}

async fn create_application(emulator: &Emulator, namespace: &str, name: &str) -> Reply {
    let body = json!({
        "Name": name,
        "Namespace": namespace,
        "ApplicationSourceConfig": {
            "ExternalUrlConfig": { "AccessUrl": "https://example.com/app" }
        },
    });
    emulator
        .send("POST", "/applications", REGION, Some(body))
        .await
}

async fn rename_application(emulator: &Emulator, identifier: &str, name: &str) -> Reply {
    emulator
        .send(
            "PATCH",
            &format!("/applications/{}", encode_label(identifier)),
            REGION,
            Some(json!({ "Name": name })),
        )
        .await
}

async fn stored_application_name(emulator: &Emulator, identifier: &str) -> Option<String> {
    emulator
        .send(
            "GET",
            &format!("/applications/{}", encode_label(identifier)),
            REGION,
            None,
        )
        .await
        .string("Name")
}

async fn create_data_integration(emulator: &Emulator, name: &str, kms_key: &str) -> Reply {
    emulator
        .send(
            "POST",
            "/dataIntegrations",
            REGION,
            Some(json!({ "Name": name, "KmsKey": kms_key })),
        )
        .await
}

async fn rename_data_integration(emulator: &Emulator, identifier: &str, name: &str) -> Reply {
    emulator
        .send(
            "PATCH",
            &format!("/dataIntegrations/{}", encode_label(identifier)),
            REGION,
            Some(json!({ "Name": name })),
        )
        .await
}

async fn stored_data_integration_name(emulator: &Emulator, identifier: &str) -> Option<String> {
    emulator
        .send(
            "GET",
            &format!("/dataIntegrations/{}", encode_label(identifier)),
            REGION,
            None,
        )
        .await
        .string("Name")
}

fn assert_accepted(label: &str, what: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 200,
        "case {label:?}: {what} must be admitted, got {} / {:?} with body {}",
        reply.status, reply.error_type, reply.body
    );
}

fn id_of(label: &str, reply: &Reply) -> String {
    reply.string("Id").unwrap_or_else(|| {
        panic!(
            "case {label:?}: the create reported no Id, body {}",
            reply.body
        )
    })
}

/// The sentence a breach of the data-integration name invariant is answered with,
/// whichever operation makes it: the name IS the identity the caller addresses the
/// resource by, so it is the one value the sentence carries.
fn data_integration_name_already_exists(name: &str) -> String {
    format!("A data integration named {name} already exists.")
}

/// The status, error code and message of one refusal — everything a client branches on.
fn refusal(reply: &Reply) -> (u16, String, Option<String>) {
    (reply.status, reply.error_type.clone(), reply.message())
}

#[tokio::test]
async fn the_application_create_and_the_rename_admit_exactly_the_same_pairs() {
    for (label, namespace, name) in application_identities() {
        let emulator = Emulator::new();

        let holder = create_application(&emulator, &namespace, &name).await;
        assert_accepted(label, "the application holding the pair", &holder);
        let holder_id = id_of(label, &holder);
        let subject = create_application(&emulator, &namespace, "subject of the rename").await;
        assert_accepted(label, "the application to be renamed", &subject);
        let subject_id = id_of(label, &subject);

        // The pair another application holds: refused by the create and by the rename,
        // with the one answer this service gives that breach.
        let created_again = create_application(&emulator, &namespace, &name).await;
        let renamed = rename_application(&emulator, &subject_id, &name).await;
        assert_refused_as_name_in_use(label, &created_again);
        assert_refused_as_name_in_use(label, &renamed);
        assert_eq!(
            refusal(&renamed),
            refusal(&created_again),
            "case {label:?}: the rename must answer the create's refusal ({:?}), got {:?}",
            refusal(&created_again),
            refusal(&renamed)
        );

        // The pair the resource ITSELF holds is no collision with itself: a rename onto the
        // name the application already carries is admitted, which is the only way the two
        // call sites differ.
        let unchanged = rename_application(&emulator, &subject_id, "subject of the rename").await;
        assert_accepted(
            label,
            "a rename onto the name the application holds",
            &unchanged,
        );

        // The identity is scoped by the namespace for BOTH call sites: the same name under
        // another namespace is a different identity, so the create takes it and a rename
        // moves onto it.
        let elsewhere = create_application(&emulator, OTHER_NAMESPACE, &name).await;
        assert_accepted(label, "the same name under another namespace", &elsewhere);
        let movable = create_application(&emulator, OTHER_NAMESPACE, "to be renamed").await;
        assert_accepted(
            label,
            "the second application of the other namespace",
            &movable,
        );
        let movable_id = id_of(label, &movable);
        let moved = rename_application(&emulator, &movable_id, "renamed elsewhere").await;
        assert_accepted(label, "a rename onto a free name", &moved);

        // Every refused call persisted nothing, and the admitted ones are what the store
        // reports back.
        let stored_subject = stored_application_name(&emulator, &subject_id).await;
        assert_eq!(
            stored_subject.as_deref(),
            Some("subject of the rename"),
            "case {label:?}: a refused rename must leave the stored Name, got \
             {stored_subject:?}"
        );
        let stored_holder = stored_application_name(&emulator, &holder_id).await;
        assert_eq!(
            stored_holder.as_deref(),
            Some(name.as_str()),
            "case {label:?}: the holder of the pair must be untouched, got {stored_holder:?}"
        );
        let stored_moved = stored_application_name(&emulator, &movable_id).await;
        assert_eq!(
            stored_moved.as_deref(),
            Some("renamed elsewhere"),
            "case {label:?}: an admitted rename must be stored, got {stored_moved:?}"
        );
    }
}

#[tokio::test]
async fn the_data_integration_create_and_the_rename_admit_exactly_the_same_names() {
    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;

    for (row, (label, name)) in data_integration_identities().into_iter().enumerate() {
        let holder = create_data_integration(&emulator, &name, &kms_key).await;
        assert_accepted(label, "the integration holding the name", &holder);
        let holder_id = id_of(label, &holder);
        let subject_name = format!("subject-of-row-{row}");
        let subject = create_data_integration(&emulator, &subject_name, &kms_key).await;
        assert_accepted(label, "the integration to be renamed", &subject);
        let subject_id = id_of(label, &subject);

        // The name another integration holds: refused by the create and by the rename,
        // each as the error its own model declares, both carrying the one sentence.
        let created_again = create_data_integration(&emulator, &name, &kms_key).await;
        let renamed = rename_data_integration(&emulator, &subject_id, &name).await;
        let sentence = data_integration_name_already_exists(&name);
        assert_eq!(
            refusal(&created_again),
            (
                409,
                "DuplicateResourceException".to_string(),
                Some(sentence.clone())
            ),
            "case {label:?}: expected the create's duplicate refusal carrying {sentence:?}, \
             got {:?}",
            refusal(&created_again)
        );
        assert_eq!(
            refusal(&renamed),
            (
                400,
                "InvalidRequestException".to_string(),
                Some(sentence.clone())
            ),
            "case {label:?}: expected the rename's invalid-request refusal carrying \
             {sentence:?}, got {:?}",
            refusal(&renamed)
        );

        // The name the integration ITSELF holds is no collision with itself.
        let unchanged = rename_data_integration(&emulator, &subject_id, &subject_name).await;
        assert_accepted(
            label,
            "a rename onto the name the integration holds",
            &unchanged,
        );

        // A free name is admitted by the rename exactly as the create admits one.
        let free_name = format!("free-name-of-row-{row}");
        let moved = rename_data_integration(&emulator, &subject_id, &free_name).await;
        assert_accepted(label, "a rename onto a free name", &moved);
        let stored_subject = stored_data_integration_name(&emulator, &subject_id).await;
        assert_eq!(
            stored_subject.as_deref(),
            Some(free_name.as_str()),
            "case {label:?}: an admitted rename must be stored, got {stored_subject:?}"
        );
        let stored_holder = stored_data_integration_name(&emulator, &holder_id).await;
        assert_eq!(
            stored_holder.as_deref(),
            Some(name.as_str()),
            "case {label:?}: the holder of the name must be untouched, got {stored_holder:?}"
        );
    }
}

#[tokio::test]
async fn a_name_differing_only_in_case_is_a_different_identity_for_both_call_sites() {
    // Both predicates compare the identity as the caller wrote it, so a name differing only
    // in case names another resource — for the create and for the rename alike — while the
    // identity itself is still refused to both.
    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;
    let label = "a name differing only in case";

    let held = create_application(&emulator, "casing", "CasedApplication").await;
    assert_accepted(label, "the application holding the pair", &held);
    let variant = create_application(&emulator, "casing", "casedapplication").await;
    assert_accepted(label, "the lower-cased name as its own identity", &variant);
    let variant_id = id_of(label, &variant);
    let renamed = rename_application(&emulator, &variant_id, "CASEDAPPLICATION").await;
    assert_accepted(label, "a rename onto the upper-cased name", &renamed);
    let onto_held = rename_application(&emulator, &variant_id, "CasedApplication").await;
    assert_refused_as_name_in_use(label, &onto_held);
    assert_eq!(
        onto_held.message().as_deref(),
        Some(NAME_ALREADY_IN_USE),
        "case {label:?}: expected {NAME_ALREADY_IN_USE:?}, got {:?}",
        onto_held.message()
    );

    let integration = create_data_integration(&emulator, "CasedIntegration", &kms_key).await;
    assert_accepted(label, "the integration holding the name", &integration);
    let lower = create_data_integration(&emulator, "casedintegration", &kms_key).await;
    assert_accepted(label, "the lower-cased name as its own identity", &lower);
    let lower_id = id_of(label, &lower);
    let onto_integration = rename_data_integration(&emulator, &lower_id, "CasedIntegration").await;
    assert_eq!(
        refusal(&onto_integration),
        (
            400,
            "InvalidRequestException".to_string(),
            Some(data_integration_name_already_exists("CasedIntegration"))
        ),
        "case {label:?}: expected the rename onto the held name to be refused, got {:?}",
        refusal(&onto_integration)
    );
}
