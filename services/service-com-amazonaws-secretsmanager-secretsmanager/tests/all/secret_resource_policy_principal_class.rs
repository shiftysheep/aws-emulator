// SPDX-License-Identifier: CC0-1.0

//! How a resource-policy refusal CLASSIFIES the defect it refuses, across the two channels
//! that read a resource policy — the reporting one (`ValidateResourcePolicy`) and the
//! attaching one (`PutResourcePolicy`).
//!
//! The rule under test: a document whose statement names, under the principal type that
//! names an identity by account, an identifier that is no principal of any account — a bare
//! name, a half-written ARN, a number that is no account id — is refused for the PRINCIPAL
//! it names; a document the policy language cannot read at all — a statement that names no
//! principal whatsoever, and one that names a principal by a PATTERN rather than by an
//! identity, the wildcard standing for every principal only as the whole identifier — is
//! refused for the document's SYNTAX; both channels state the same sentence for the same
//! document, and a refused attach stores nothing.
//!
//! The rows span the form the unusable identifier is written in (a bare string, a value
//! under the principal type, one identifier among usable ones), which element names it
//! (`Principal` and its complement), which statement of the document carries it, where a
//! wildcard sits in a patterned identifier (the account field, a resource name, inside a
//! name, as the whole identifier), and the ways a text is no policy document at all — with
//! a document naming an identity of this account as the row that is refused by neither
//! channel.

use serde_json::{json, Value};
use service_com_amazonaws_secretsmanager_secretsmanager::state::{
    VALIDATE_SYNTAX_ERROR_MESSAGE, VALIDATE_UNSUPPORTED_PRINCIPAL_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::secret_client_request_token::{call, emulator, ok, refusal, with_staked_version};

/// The refusal both channels state for a document naming a principal this service cannot
/// grant to or deny, and the one they state for a text that is no policy document: the
/// `MalformedPolicyDocumentException` code with the sentence for each class.
const MALFORMED_POLICY_CODE: &str = "MalformedPolicyDocumentException";

/// What a row expects of both channels for one document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The document is read by both channels: validated at 200 and attached.
    Read,
    /// Both channels refuse it with this sentence.
    Refused(&'static str),
}

/// A one-statement document naming `principal` under `element`, rendered through
/// `serde_json` so it is a document the service has to parse rather than one it can match on.
fn document(element: &str, effect: &str, principal: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            element: principal,
            "Action": "secretsmanager:GetSecretValue",
            "Resource": "*",
        }],
    })
    .to_string()
}

/// The `ResourcePolicy` a read reports, absent when the secret carries no document.
async fn attached(router: &MultiServiceRouter, secret_id: &str, case: &str) -> Option<String> {
    let read = ok(
        router,
        "GetResourcePolicy",
        &json!({"SecretId": secret_id}),
        case,
    )
    .await;
    read.get("ResourcePolicy")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Send one request and return its status, wire error code and message; the code and the
/// message are empty for a response that carries neither.
async fn answered(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, String, String) {
    let (status, parsed) = call(router, operation, &with_staked_version(operation, body)).await;
    let (code, message) = refusal(&parsed);
    (status, code, message)
}

#[tokio::test]
async fn a_principal_that_names_no_account_is_refused_for_the_principal_on_both_channels() {
    let account = engine::emulator_account_id();
    let root = format!("arn:aws:iam::{account}:root");
    let unsupported = Expected::Refused(VALIDATE_UNSUPPORTED_PRINCIPAL_MESSAGE);
    let syntax = Expected::Refused(VALIDATE_SYNTAX_ERROR_MESSAGE);

    // (case, document, what both channels answer)
    let rows: Vec<(&str, String, Expected)> = vec![
        (
            "an identity of this account",
            document("Principal", "Allow", json!({"AWS": &root})),
            Expected::Read,
        ),
        (
            "a bare name under the account principal type",
            document("Principal", "Allow", json!({"AWS": "reader"})),
            unsupported,
        ),
        (
            "a bare name written as the principal itself",
            document("Principal", "Allow", json!("reader")),
            unsupported,
        ),
        (
            "an ARN broken off before its account field",
            document("Principal", "Allow", json!({"AWS": "arn:aws:iam::"})),
            unsupported,
        ),
        (
            "an ARN whose account field is empty",
            document("Principal", "Allow", json!({"AWS": "arn:aws:iam:::role/reader"})),
            unsupported,
        ),
        (
            "an ARN whose account field is no account id",
            document("Principal", "Allow", json!({"AWS": "arn:aws:iam::12345:role/reader"})),
            unsupported,
        ),
        (
            "a number too short to be an account id",
            document("Principal", "Allow", json!({"AWS": "12345"})),
            unsupported,
        ),
        (
            "one unusable identifier among usable ones",
            document("Principal", "Allow", json!({"AWS": [&root, "reader"]})),
            unsupported,
        ),
        (
            "an unusable identifier under the principal complement",
            document("NotPrincipal", "Deny", json!({"AWS": "reader"})),
            unsupported,
        ),
        (
            "an unusable identifier in the second of two statements",
            json!({
                "Version": "2012-10-17",
                "Statement": [
                    {
                        "Effect": "Allow",
                        "Principal": {"AWS": &root},
                        "Action": "secretsmanager:GetSecretValue",
                        "Resource": "*",
                    },
                    {
                        "Effect": "Allow",
                        "Principal": {"AWS": "reader"},
                        "Action": "secretsmanager:GetSecretValue",
                        "Resource": "*",
                    },
                ],
            })
            .to_string(),
            unsupported,
        ),
        (
            // The wildcard names EVERY principal, and does so only as the whole identifier:
            // "you cannot use a wildcard to match part of a principal name or ARN" (the IAM
            // User Guide's `Principal` element), so an identifier that merely carries one
            // names neither every principal nor one — the SYNTAX class rather than the
            // principal one.
            "an ARN whose account field is the wildcard",
            document("Principal", "Allow", json!({"AWS": "arn:aws:iam::*:root"})),
            syntax,
        ),
        (
            "an ARN whose resource name is the wildcard",
            document(
                "Principal",
                "Allow",
                json!({"AWS": format!("arn:aws:iam::{account}:role/*")}),
            ),
            syntax,
        ),
        (
            "a wildcard inside the resource name of an ARN",
            document(
                "Principal",
                "Allow",
                json!({"AWS": format!("arn:aws:iam::{account}:role/app-*-reader")}),
            ),
            syntax,
        ),
        (
            "the single-character wildcard inside the resource name of an ARN",
            document(
                "Principal",
                "Allow",
                json!({"AWS": format!("arn:aws:iam::{account}:role/reade?")}),
            ),
            syntax,
        ),
        (
            "an account id written as a pattern",
            document("Principal", "Allow", json!({"AWS": "0000*"})),
            syntax,
        ),
        (
            "a service principal written as a pattern",
            document("Principal", "Allow", json!({"Service": "*.amazonaws.com"})),
            syntax,
        ),
        (
            "a patterned identifier beside one that names an identity",
            document(
                "Principal",
                "Allow",
                json!({"AWS": [&root, "arn:aws:iam::*:root"]}),
            ),
            syntax,
        ),
        (
            "a patterned identifier under the principal complement",
            document("NotPrincipal", "Deny", json!({"AWS": "arn:aws:iam::*:root"})),
            syntax,
        ),
        (
            // The wildcard as the WHOLE identifier names every principal, which is a
            // document both channels read — under the type and without it alike.
            "the wildcard as the whole identifier under the account type",
            document("Principal", "Allow", json!({"AWS": "*"})),
            Expected::Read,
        ),
        (
            "the wildcard as the whole untyped identifier",
            document("Principal", "Allow", json!("*")),
            Expected::Read,
        ),
        (
            // No principal element at all: the document describes no grant the policy
            // language can read, which is the SYNTAX class rather than the principal one.
            "a statement naming no principal at all",
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Action": "secretsmanager:GetSecretValue",
                    "Resource": "*",
                }],
            })
            .to_string(),
            syntax,
        ),
        (
            "a principal element naming nobody",
            document("Principal", "Allow", json!({})),
            syntax,
        ),
        (
            "a text that is no policy document",
            "this is not a policy".to_string(),
            syntax,
        ),
    ];

    let router = emulator();
    let name = "principal-class-secret";
    ok(
        &router,
        "CreateSecret",
        &with_staked_version(
            "CreateSecret",
            &json!({"Name": name, "SecretString": "s3cret"}),
        ),
        "setup",
    )
    .await;

    for (case, policy, expected) in &rows {
        for operation in ["ValidateResourcePolicy", "PutResourcePolicy"] {
            let row = format!("{case}/{operation}");
            let (status, code, message) = answered(
                &router,
                operation,
                &json!({"SecretId": name, "ResourcePolicy": policy}),
            )
            .await;
            match expected {
                Expected::Read => assert_eq!(
                    status, 200,
                    "case {row:?}: expected the document to be read, got {status} with \
                     {code} {message:?}"
                ),
                Expected::Refused(sentence) => {
                    assert_eq!(
                        status, 400,
                        "case {row:?}: expected a 400 refusal, got {status} with {message:?}"
                    );
                    assert_eq!(
                        code, MALFORMED_POLICY_CODE,
                        "case {row:?}: expected {MALFORMED_POLICY_CODE}, got {code} with \
                         {message:?}"
                    );
                    assert_eq!(
                        message, *sentence,
                        "case {row:?}: expected the refusal {sentence:?}, got {message:?}"
                    );
                }
            }
        }

        // A refused attach stores nothing, and the one document both channels read is the
        // one a later read reports — so the classification above decided the answer, not a
        // document that slipped into the store.
        let reported = attached(&router, name, case).await;
        match expected {
            Expected::Read => {
                assert!(
                    reported.is_some(),
                    "case {case:?}: expected the read document to be attached, got {reported:?}"
                );
                ok(
                    &router,
                    "DeleteResourcePolicy",
                    &json!({"SecretId": name}),
                    case,
                )
                .await;
            }
            Expected::Refused(_) => assert_eq!(
                reported, None,
                "case {case:?}: expected a refused attach to store nothing, got {reported:?}"
            ),
        }
    }
}
