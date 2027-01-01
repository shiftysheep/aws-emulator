// SPDX-License-Identifier: CC0-1.0

//! How this service states a value its request BODY carried that fell outside a `@pattern`
//! its model declares.
//!
//! The rule under test: a request whose JSON BODY is refused by one of the model's own
//! `@pattern` constraints is answered HTTP 400 `ValidationException` whose lower-case
//! `message` is one bracketed list of the findings the body-schema validator in front of this
//! service produced — each finding naming the expression the value had to match and the string
//! the request sent, and nothing else. No member name, no count, and none of the "N validation
//! error(s) detected" framing.
//!
//! A value the request carried OUTSIDE its body — an `@httpLabel` path segment, an
//! `@httpQuery` parameter — is in no body, so that validator never reads it and it is refused
//! in the validation envelope instead. That half of the rule is `request_line_refusal`; the
//! two together are what the one member name this model binds both ways distinguishes.
//!
//! The finding's text is fixed; its two variable parts come from the model and from the
//! request, so the rows below vary both: five members across two operations, each with its own
//! published pattern, each sent its own malformed value, as a top-level body member and as a
//! member nested inside a union member of one. The recorded `CreateConnector` refusal is ONE
//! row.
//!
//! A value nested inside a member the model types as a UNION is reported by the clause for
//! that class instead — the choice it failed, not the value that failed it — which is
//! `body_constraint_findings`' subject; the rows here that carry one state that clause.
//!
//! Every pattern below is quoted from the model (smithy_query shape=ConnectorArn,
//! CertificateAuthorityArn,VpcEndpointId,AzureApplicationId,AzureDomain) and every value is
//! inside that member's own `@length` bounds, so the one constraint each row breaks is the
//! pattern.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{self, new_router, Answer};

/// The Region these cases are signed for.
const REGION: &str = "eu-west-2";

/// `ConnectorArn`'s published pattern (length 5..200).
const CONNECTOR_ARN_PATTERN: &str = r"^arn:aws(-[a-z]+)*:pca-connector-scep:[a-z]+(-[a-z]+)+-[1-9]\d*:\d{12}:connector\/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$";

/// `CertificateAuthorityArn`'s published pattern (length 5..200).
const CERTIFICATE_AUTHORITY_ARN_PATTERN: &str = r"^arn:aws(-[a-z]+)*:acm-pca:[a-z]+(-[a-z]+)+-[1-9]\d*:\d{12}:certificate-authority\/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$";

/// `VpcEndpointId`'s published pattern (length 13..22).
const VPC_ENDPOINT_ID_PATTERN: &str = r"^vpce-[0-9a-f]{8}([0-9a-f]{9})?$";

/// `AzureApplicationId`'s published pattern (length 15..100), for the union-nested row that
/// breaks it — the clause stated for such a value names no expression, which is the rule.
const AZURE_APPLICATION_ID_PATTERN: &str = r"^[a-zA-Z0-9]{2,15}-[a-zA-Z0-9]{2,15}-[a-zA-Z0-9]{2,15}-[a-zA-Z0-9]{2,15}-[a-zA-Z0-9]{2,15}$";

/// `AzureDomain`'s published pattern (length 1..256), likewise.
const AZURE_DOMAIN_PATTERN: &str = r"^[a-zA-Z0-9._-]+$";

/// A well-formed private-CA ARN, for the rows whose refusal is about another member.
const CA_ARN: &str =
    "arn:aws:acm-pca:eu-west-2:000000000000:certificate-authority/11111111-2222-3333-4444-555555555555";

/// A well-formed Azure application id, likewise.
const AZURE_APPLICATION_ID: &str = "0123456789ab-cdef-0123-4567-89abcdef0123";

/// The sentence the rule requires, spelled here rather than read back out of the service, so
/// a change to either side is a failure rather than a tautology.
fn expected_message(pattern: &str, value: &str) -> String {
    format!("[ECMA 262 regex \"{pattern}\" does not match input string \"{value}\"]")
}

/// The clause that layer states instead for a value sent inside a union-typed member: the
/// choice it failed, over the alternatives the model declares for that union
/// (`MobileDeviceManagement`: one, `Intune`).
fn expected_choice_message(alternatives: usize) -> String {
    format!("[instance failed to match exactly one schema (matched 0 out of {alternatives})]")
}

/// The alternatives `MobileDeviceManagement` declares (smithy_query shape=MobileDeviceManagement).
const INTUNE_ALTERNATIVES: usize = 1;

/// One row: what is malformed, the request that carries it, and the message the rule requires.
struct Row {
    name: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    expected: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The recorded row: a create whose referenced CA ARN is not an ARN.
        Row {
            name: "CreateConnector's CertificateAuthorityArn",
            method: "POST",
            path: "/connectors".to_string(),
            body: Some(json!({ "CertificateAuthorityArn": "not-an-arn" })),
            expected: expected_message(CERTIFICATE_AUTHORITY_ARN_PATTERN, "not-an-arn"),
        },
        // A patterned member in the body of the same create, alongside a well-formed CA.
        Row {
            name: "CreateConnector's VpcEndpointId",
            method: "POST",
            path: "/connectors".to_string(),
            body: Some(json!({
                "CertificateAuthorityArn": CA_ARN,
                "VpcEndpointId": "vpce-zzzzzzzzz",
            })),
            expected: expected_message(VPC_ENDPOINT_ID_PATTERN, "vpce-zzzzzzzzz"),
        },
        // A patterned member nested inside a union member of that create, which the choice
        // clause is stated for instead.
        Row {
            name: "CreateConnector's Intune AzureApplicationId",
            method: "POST",
            path: "/connectors".to_string(),
            body: Some(json!({
                "CertificateAuthorityArn": CA_ARN,
                "MobileDeviceManagement": {
                    "Intune": {
                        "AzureApplicationId": "not-an-application-id!!",
                        "Domain": "example.onmicrosoft.com",
                    }
                },
            })),
            expected: expected_choice_message(INTUNE_ALTERNATIVES),
        },
        Row {
            name: "CreateConnector's Intune Domain",
            method: "POST",
            path: "/connectors".to_string(),
            body: Some(json!({
                "CertificateAuthorityArn": CA_ARN,
                "MobileDeviceManagement": {
                    "Intune": {
                        "AzureApplicationId": AZURE_APPLICATION_ID,
                        "Domain": "not a domain",
                    }
                },
            })),
            expected: expected_choice_message(INTUNE_ALTERNATIVES),
        },
        // And a body member of another operation, so the rule is not one operation's.
        Row {
            name: "CreateChallenge's ConnectorArn",
            method: "POST",
            path: "/challenges".to_string(),
            body: Some(json!({ "ConnectorArn": "not-an-arn" })),
            expected: expected_message(CONNECTOR_ARN_PATTERN, "not-an-arn"),
        },
    ]
}

async fn send(router: &MultiServiceRouter, row: &Row) -> Answer {
    harness::call(router, REGION, row.method, &row.path, row.body.clone()).await
}

/// Every member the model gives a `@pattern` and binds to the request BODY, at every depth one
/// appears at, is refused with the one finding the rule requires — the choice clause where that
/// member sits inside a union.
#[tokio::test]
async fn a_value_outside_a_modelled_pattern_is_refused_the_way_this_service_words_it() {
    let (router, _engine) = new_router();
    // The expressions the union-nested rows break are quoted above; the rule is that NO finding
    // names them, which is what the choice clause those rows expect asserts.
    for pattern in [AZURE_APPLICATION_ID_PATTERN, AZURE_DOMAIN_PATTERN] {
        assert!(
            !expected_choice_message(INTUNE_ALTERNATIVES).contains(pattern),
            "the choice clause states no expression, got {:?}",
            expected_choice_message(INTUNE_ALTERNATIVES)
        );
    }
    for row in rows() {
        let case = row.name;
        let answer = send(&router, &row).await;
        assert_eq!(
            (answer.status, answer.error_type.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {} / {:?}",
            answer.status,
            answer.body
        );
        let message = answer.body["message"].as_str().unwrap_or_default();
        assert_eq!(
            message, row.expected,
            "case {case:?}: expected this service's own body finding, got {message:?}"
        );
        // The two things a body finding does NOT carry: the count-and-member envelope this
        // service answers a REQUEST-LINE value in (`request_line_refusal`), and any mention
        // of the member's own name.
        assert!(
            !message.contains("validation error"),
            "case {case:?}: the refusal must not use the count envelope, got {message:?}"
        );
        assert!(
            !message.to_lowercase().contains("arn'") && !message.contains("at '"),
            "case {case:?}: the refusal names no member, got {message:?}"
        );
    }
}

/// The refusal reports the value the REQUEST sent, so two requests breaking the same pattern
/// are worded differently — nothing here is a value this emulator remembered.
#[tokio::test]
async fn the_refusal_states_the_value_the_request_sent() {
    let (router, _engine) = new_router();
    // Every value is inside `CertificateAuthorityArn`'s own `@length(5, 200)`, so the one
    // constraint each breaks is the pattern: a value that also falls outside a length bound
    // is a refusal about two constraints, which this service's one-event wording does not
    // cover and the framework states instead.
    for value in [
        "xxxxx",
        "arn:aws:acm-pca:eu-west-2:000000000000:certificate-authority/not-a-uuid",
        "ARN:AWS:ACM-PCA",
        "_____",
    ] {
        let answer = harness::call(
            &router,
            REGION,
            "POST",
            "/connectors",
            Some(json!({ "CertificateAuthorityArn": value })),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {value:?}: expected 400, got {} / {:?}",
            answer.status, answer.body
        );
        let message = answer.body["message"].as_str().unwrap_or_default();
        assert_eq!(
            message,
            expected_message(CERTIFICATE_AUTHORITY_ARN_PATTERN, value),
            "case {value:?}: the refusal must state the value the request sent, got {message:?}"
        );
    }
}
