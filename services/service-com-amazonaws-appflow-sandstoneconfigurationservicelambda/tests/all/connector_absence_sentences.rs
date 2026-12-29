// SPDX-License-Identifier: CC0-1.0

//! WHEN a request addresses a custom connector REGISTRATION the account does not hold, end to end
//! over HTTP.
//!
//! RULE: the message of a refusal is the sentence the operation that RAISES it words, so AppFlow's
//! wordings of one absent registration stay apart — an `UnregisterConnector` states
//! `Connector with Label `, the label the request carried verbatim and ` does not exist`, with the
//! capital on `Label` and no terminating period, while an `UpdateConnectorRegistration` states one
//! generic sentence that interpolates nothing at all, not even the label it was addressed with,
//! and a `DescribeConnector` states `Connector with label `, that same label and ` not found.`.
//! The status (404) and the modelled shape (`ResourceNotFoundException`, whose single member is
//! `message` — `smithy_query(query="operation", operation="DescribeConnector,
//! UnregisterConnector,UpdateConnectorRegistration")`) are the same for all three.
//!
//! The rows span what the unregister sentence generalises over: the FORM and the LENGTH of the
//! label the request carries — the character classes `ConnectorLabel` admits
//! (`smithy_query(query="shape", shape="ConnectorLabel")`: `@length` 0..256, `@pattern`
//! `^[a-zA-Z0-9][\w!@#.-]+$`), its shortest and its longest admissible value — how the account came
//! to hold no registration under that label (never registered, registered and then unregistered,
//! another connector registered under another label), and whether the unregister is forced.
//!
//! The harness (`call`, `Answer`) is the one `flow_lifecycle` drives the service with, so these
//! cases reach the service exactly the way a client does.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::flow_lifecycle::{appflow, call, Answer};

/// The URIs the operations under test are bound to, as this service's model binds them.
const UNREGISTER: &str = "/unregister-connector";
const UPDATE_REGISTRATION: &str = "/update-connector-registration";
const REGISTER: &str = "/register-connector";
const DESCRIBE: &str = "/describe-connector";

/// The `connectorType` a connector this account registered itself is of, which is what a
/// `DescribeConnector` addressed by LABEL names
/// (`smithy_query(query="shape", shape="ConnectorType")`: `CustomConnector`).
const CUSTOM_CONNECTOR: &str = "CustomConnector";

/// The one provisioning type the model declares
/// (`smithy_query(query="shape", shape="ConnectorProvisioningType")`: `LAMBDA`).
const LAMBDA: &str = "LAMBDA";

/// The modelled refusal both operations answer for a registration the account does not hold.
const NOT_FOUND_STATUS: u16 = 404;
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The label a connector is registered under in the [`Absence::AnotherConnectorRegistered`] rows.
const OTHER_LABEL: &str = "AnotherConnector";

/// How the account came to hold no registration under the label a request names.
#[derive(Clone, Copy, Debug)]
enum Absence {
    /// Nothing was ever registered under the label.
    NeverRegistered,
    /// A connector was registered under the label and then unregistered.
    Unregistered,
    /// The account holds a registration, under another label.
    AnotherConnectorRegistered,
}

/// The labels a request is addressed with: one row per form and length the model admits.
///
/// Every value satisfies `ConnectorLabel`'s `@pattern` and `@length`, and the punctuation row
/// carries each character the pattern lists beyond `\w`. The pattern's first character class
/// followed by one-or-more makes two characters the shortest value it admits.
fn addressed_labels() -> Vec<(&'static str, String)> {
    vec![
        ("a plain label", "AcmeCrm".to_string()),
        (
            "mixed case with underscores and digits",
            "Acme_Crm_42".to_string(),
        ),
        (
            "every punctuation character the pattern admits",
            "A1!@#.-_".to_string(),
        ),
        ("the shortest label the pattern admits", "Ab".to_string()),
        ("the longest label the length allows", "L".repeat(256)),
    ]
}

/// The sentence an `UnregisterConnector` of an absent registration is refused with, written out
/// here rather than read from the crate's own formatter so this suite pins the text.
fn unregister_absence(connector_label: &str) -> String {
    format!("Connector with Label {connector_label} does not exist")
}

/// The entirely fixed sentence an `UpdateConnectorRegistration` of an absent registration is
/// refused with.
const DESIRED_RESOURCE_ABSENT: &str = "The desired resource does not exist.";

/// The sentence a `DescribeConnector` addressed by a label the account holds no registration
/// under is refused with: the third of the three wordings, lower-case `label` and a terminating
/// period, written out here so this suite pins the text rather than the crate's formatter.
fn describe_absence(connector_label: &str) -> String {
    format!("Connector with label {connector_label} not found.")
}

/// Register a custom connector under `label`, as a client deploying one does.
async fn register(router: &MultiServiceRouter, label: &str) -> Answer {
    call(
        router,
        REGISTER,
        &json!({
            "connectorLabel": label,
            "description": "a connector the suite stands up",
            "connectorProvisioningType": LAMBDA,
            "connectorProvisioningConfig": {
                "lambda": {
                    "lambdaArn":
                        "arn:aws:lambda:us-east-1:000000000000:function:absence-sentences",
                },
            },
        }),
    )
    .await
}

/// Stand an account up in the state `absence` names, holding no registration under `label`.
async fn account_without(router: &MultiServiceRouter, absence: Absence, label: &str) {
    match absence {
        Absence::NeverRegistered => {}
        Absence::Unregistered => {
            let registered = register(router, label).await;
            assert!(
                registered.is_ok(),
                "setup {label:?} {absence:?}: expected the register to be served, got {} {:?}",
                registered.status,
                registered.body
            );
            let unregistered =
                call(router, UNREGISTER, &json!({ "connectorLabel": label })).await;
            assert!(
                unregistered.is_ok(),
                "setup {label:?} {absence:?}: expected the unregister to succeed, got {} {:?}",
                unregistered.status,
                unregistered.body
            );
        }
        Absence::AnotherConnectorRegistered => {
            let registered = register(router, OTHER_LABEL).await;
            assert!(
                registered.is_ok(),
                "setup {label:?} {absence:?}: expected the register to be served, got {} {:?}",
                registered.status,
                registered.body
            );
        }
    }
}

/// RULE, every label-addressed operation at once: the three operations one absent registration can
/// be addressed by each word that absence with their OWN sentence, so no two of them share one
/// formatter — the describe states `Connector with label ` + the label + ` not found.`, the
/// unregister `Connector with Label ` + the label + ` does not exist`, and the update the sentence
/// that carries no label at all. The status and the modelled shape are the same for all three.
#[tokio::test]
async fn each_label_addressed_operation_words_the_absence_in_its_own_sentence() {
    for absence in [
        Absence::NeverRegistered,
        Absence::Unregistered,
        Absence::AnotherConnectorRegistered,
    ] {
        for (case, label) in addressed_labels() {
            let router = appflow();
            account_without(&router, absence, &label).await;

            let answers = [
                (
                    "DescribeConnector",
                    call(
                        &router,
                        DESCRIBE,
                        &json!({ "connectorType": CUSTOM_CONNECTOR, "connectorLabel": label }),
                    )
                    .await,
                    describe_absence(&label),
                ),
                (
                    "UnregisterConnector",
                    call(&router, UNREGISTER, &json!({ "connectorLabel": label })).await,
                    unregister_absence(&label),
                ),
                (
                    "UpdateConnectorRegistration",
                    call(
                        &router,
                        UPDATE_REGISTRATION,
                        &json!({ "connectorLabel": label }),
                    )
                    .await,
                    DESIRED_RESOURCE_ABSENT.to_string(),
                ),
            ];

            for (operation, answer, expected) in &answers {
                assert_eq!(
                    (answer.status, answer.error.as_str()),
                    (NOT_FOUND_STATUS, NOT_FOUND),
                    "case {case:?} {absence:?} {operation}: expected the modelled 404, got {} {:?}",
                    answer.status,
                    answer.body
                );
                assert_eq!(
                    answer.string("message"),
                    expected.as_str(),
                    "case {case:?} {absence:?} {operation}: expected {expected:?}, got {:?}",
                    answer.body
                );
            }

            // No two of the three are one sentence: a shared formatter would collapse them.
            for (first, second) in [(0usize, 1usize), (0, 2), (1, 2)] {
                assert_ne!(
                    answers[first].1.string("message"),
                    answers[second].1.string("message"),
                    "case {case:?} {absence:?}: expected {} and {} to word the absence \
                     differently, got {:?}",
                    answers[first].0,
                    answers[second].0,
                    answers[first].1.string("message")
                );
            }
        }
    }
}

/// RULE, the unregister half: an `UnregisterConnector` naming a label the account holds no
/// registration under is the modelled 404 `ResourceNotFoundException`, worded with the capital on
/// `Label`, the label carried through verbatim and no terminating period — whatever the form or
/// length of that label, however the account came to hold no registration under it, and whether or
/// not the unregister is forced.
#[tokio::test]
async fn an_unregister_of_an_absent_registration_names_the_label_it_carried() {
    for absence in [
        Absence::NeverRegistered,
        Absence::Unregistered,
        Absence::AnotherConnectorRegistered,
    ] {
        for force_delete in [None, Some(false), Some(true)] {
            for (case, label) in addressed_labels() {
                let router = appflow();
                account_without(&router, absence, &label).await;

                let mut body = json!({ "connectorLabel": label });
                if let Some(force_delete) = force_delete {
                    body["forceDelete"] = json!(force_delete);
                }
                let answer = call(&router, UNREGISTER, &body).await;
                assert_eq!(
                    (answer.status, answer.error.as_str()),
                    (NOT_FOUND_STATUS, NOT_FOUND),
                    "case {case:?} {absence:?} forceDelete={force_delete:?}: expected the \
                     modelled 404, got {} {:?}",
                    answer.status,
                    answer.body
                );
                let message = answer.string("message");
                assert_eq!(
                    message,
                    unregister_absence(&label),
                    "case {case:?} {absence:?} forceDelete={force_delete:?}: expected the \
                     unregister's own sentence, got {:?}",
                    answer.body
                );
                assert!(
                    !message.ends_with('.'),
                    "case {case:?} {absence:?} forceDelete={force_delete:?}: expected no \
                     terminating period, got {message:?}"
                );

                // A refused unregister takes nothing away: a connector the account does hold
                // under another label is still there afterwards.
                if matches!(absence, Absence::AnotherConnectorRegistered) {
                    let other =
                        call(&router, UNREGISTER, &json!({ "connectorLabel": OTHER_LABEL })).await;
                    assert!(
                        other.is_ok(),
                        "case {case:?} {absence:?} forceDelete={force_delete:?}: expected the \
                         registered connector to be untouched, got {} {:?}",
                        other.status,
                        other.body
                    );
                }
            }
        }
    }
}

/// RULE, both wordings at once: one absent registration, addressed by the operation that takes a
/// registration away and by the one that re-points it — two different sentences under the same
/// status and the same modelled shape, and only one of them echoes the request back.
#[tokio::test]
async fn the_two_wordings_of_one_absent_registration_stay_apart() {
    for (case, label) in addressed_labels() {
        let router = appflow();

        let unregistered = call(&router, UNREGISTER, &json!({ "connectorLabel": label })).await;
        let updated = call(
            &router,
            UPDATE_REGISTRATION,
            &json!({ "connectorLabel": label }),
        )
        .await;

        for (operation, answer, expected) in [
            (
                "UnregisterConnector",
                &unregistered,
                unregister_absence(&label),
            ),
            (
                "UpdateConnectorRegistration",
                &updated,
                DESIRED_RESOURCE_ABSENT.to_string(),
            ),
        ] {
            assert_eq!(
                (answer.status, answer.error.as_str()),
                (NOT_FOUND_STATUS, NOT_FOUND),
                "case {case:?} {operation}: expected the modelled 404, got {} {:?}",
                answer.status,
                answer.body
            );
            assert_eq!(
                answer.string("message"),
                expected,
                "case {case:?} {operation}: expected {expected:?}, got {:?}",
                answer.body
            );
        }
        // The generic sentence is the one that echoes nothing of the request, and the two are
        // never the same sentence.
        assert!(
            !updated.string("message").contains(label.as_str()),
            "case {case:?}: expected the update's sentence to name nothing, got {:?}",
            updated.body
        );
        assert_ne!(
            unregistered.string("message"),
            updated.string("message"),
            "case {case:?}: expected the two operations to word the absence differently, got {:?}",
            unregistered.string("message")
        );
    }
}
