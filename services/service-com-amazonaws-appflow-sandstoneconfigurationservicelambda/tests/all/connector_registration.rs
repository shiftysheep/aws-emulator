// SPDX-License-Identifier: CC0-1.0

//! `RegisterConnector`, end to end over HTTP.
//!
//! The rule under test: registering a custom connector STORES the registration under the
//! `connectorLabel` the request names — "the name is unique for each `ConnectorRegistration`
//! in your Amazon Web Services account" — answers with the ARN that label makes, and is
//! driven by the `@idempotencyToken` the call carries: a repeat of one token answers with the
//! registration the first call stored and stores nothing new, a token reused with input that
//! differs from that first request is refused as a conflict with the idempotency record
//! AppFlow kept for it, and a label the account already holds is a conflict too.
//!
//! Each case is asserted through a READ (`DescribeConnector`, `DescribeConnectors`) rather
//! than against the store, so what a client sees is what the registration says; the table
//! spans the classes a registration can fall into — with and without a description, with and
//! without a provisioning type, labels differing in the characters `ConnectorLabel` admits.
//!
//! The harness (`call`, `Answer`) is the one `flow_lifecycle` already drives the service
//! with, so these cases reach the service exactly the way a client does.

use serde_json::{json, Value};
use service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::state::{
    connector_label_already_exists, idempotency_record_does_not_match_request, service_state,
    CONNECTOR_TYPE_CUSTOM, CONNECTOR_TYPE_CUSTOM_TOKEN,
};

use super::flow_lifecycle::{appflow, appflow_with_engine, call, Answer, ACCOUNT, REGION};

/// The operation's HTTP binding
/// (`smithy_query(query="operation", operation="RegisterConnector")`: POST
/// `/register-connector`).
const REGISTER_CONNECTOR: &str = "/register-connector";

/// `DescribeConnector`'s HTTP binding, the read one registration is checked through.
const DESCRIBE_CONNECTOR: &str = "/describe-connector";

/// `DescribeConnectors`' HTTP binding, the listing the registrations of an account appear in.
const DESCRIBE_CONNECTORS: &str = "/describe-connectors";

/// The one provisioning type the model declares
/// (`smithy_query(query="shape", shape="ConnectorProvisioningType")`: `LAMBDA`).
const LAMBDA: &str = "LAMBDA";

/// One registration a caller asks for.
#[derive(Debug)]
struct Case {
    /// The label the registration is held under. The rows differ in the characters
    /// `ConnectorLabel` admits (`smithy_query(query="shape", shape="ConnectorLabel")`:
    /// `^[a-zA-Z0-9][\w!@#.-]+$`).
    label: &'static str,
    /// The description the request states, which the registration reports as its
    /// `connectorDescription`; `None` for a request that states none.
    description: Option<&'static str>,
    /// The provisioning type the request states; `None` for a request that states none.
    provisioning_type: Option<&'static str>,
    /// The Lambda the connector is deployed as.
    lambda_arn: &'static str,
}

/// One row per class a registration falls into: a request stating everything, one stating no
/// description, one stating no provisioning type, and labels spanning the character classes
/// `ConnectorLabel` admits.
const CASES: &[Case] = &[
    Case {
        label: "AcmeCrm",
        description: Some("The Acme CRM application"),
        provisioning_type: Some(LAMBDA),
        lambda_arn: "arn:aws:lambda:us-east-1:000000000000:function:acme-crm-connector",
    },
    // No description at all: the registration reports none either.
    Case {
        label: "BetaWarehouse",
        description: None,
        provisioning_type: Some(LAMBDA),
        lambda_arn: "arn:aws:lambda:us-east-1:000000000000:function:beta-warehouse",
    },
    // A label carrying the punctuation the pattern admits, and no provisioning type.
    Case {
        label: "Gamma.Archive-9",
        description: Some("Archives records to cold storage"),
        provisioning_type: None,
        lambda_arn: "arn:aws:lambda:us-east-1:000000000000:function:gamma-archive",
    },
    Case {
        label: "Delta_Sink#1",
        description: Some("Writes orders into the delta sink"),
        provisioning_type: Some(LAMBDA),
        lambda_arn: "arn:aws:lambda:us-east-1:000000000000:function:delta-sink",
    },
];

/// The body one case registers with, under `client_token` when it carries one.
fn registration_body(case: &Case, client_token: Option<&str>) -> Value {
    let mut body = json!({
        "connectorLabel": case.label,
        "connectorProvisioningConfig": { "lambda": { "lambdaArn": case.lambda_arn } },
    });
    if let Some(description) = case.description {
        body["description"] = json!(description);
    }
    if let Some(provisioning_type) = case.provisioning_type {
        body["connectorProvisioningType"] = json!(provisioning_type);
    }
    if let Some(client_token) = client_token {
        body["clientToken"] = json!(client_token);
    }
    body
}

/// The ARN a registration under `label` reports:
/// `arn:aws:appflow:<region>:<account>:connector/<connectorLabel>`.
fn expected_arn(label: &str) -> String {
    format!("arn:aws:appflow:{REGION}:{ACCOUNT}:connector/{label}")
}

/// The `connectorConfiguration` a `DescribeConnector` answered with.
fn configuration(answer: &Answer) -> &Value {
    answer.get("connectorConfiguration")
}

/// A string member of a configuration, or `None` when it is absent.
fn member<'a>(configuration: &'a Value, member: &str) -> Option<&'a str> {
    configuration.get(member).and_then(Value::as_str)
}

#[tokio::test]
async fn a_registered_connector_is_stored_and_read_back() {
    let router = appflow();

    for case in CASES {
        let answer = call(
            &router,
            REGISTER_CONNECTOR,
            &registration_body(case, Some(case.label)),
        )
        .await;
        assert!(
            answer.is_ok(),
            "case {case:?}: expected HTTP 200, got {answer:?}"
        );
        assert_eq!(
            answer.string("connectorArn"),
            expected_arn(case.label),
            "case {case:?}: the register answered {:?}",
            answer.string("connectorArn")
        );
    }

    // Every registration is read back through the operation that reads ONE of them, so the
    // values can only have come from the store: the call that writes is not the call that
    // reads.
    for case in CASES {
        let answer = call(
            &router,
            DESCRIBE_CONNECTOR,
            &json!({ "connectorType": CONNECTOR_TYPE_CUSTOM, "connectorLabel": case.label }),
        )
        .await;
        assert!(
            answer.is_ok(),
            "case {case:?}: expected the registration to be described, got {answer:?}"
        );
        let reported = configuration(&answer).clone();
        assert_eq!(
            member(&reported, "connectorLabel"),
            Some(case.label),
            "case {case:?}: reported {reported:?}"
        );
        assert_eq!(
            member(&reported, "connectorType"),
            Some(CONNECTOR_TYPE_CUSTOM_TOKEN),
            "case {case:?}: reported {reported:?}"
        );
        assert_eq!(
            member(&reported, "connectorDescription"),
            case.description,
            "case {case:?}: reported {reported:?}"
        );
        assert_eq!(
            member(&reported, "connectorProvisioningType"),
            case.provisioning_type,
            "case {case:?}: reported {reported:?}"
        );
        assert_eq!(
            member(&reported, "connectorArn").map(str::to_string),
            Some(expected_arn(case.label)),
            "case {case:?}: reported {reported:?}"
        );
        // The provisioning the registration stated comes back with it: the Lambda the
        // connector is deployed as is part of the registration, not just a value the
        // register call consumed.
        assert_eq!(
            reported.get("connectorProvisioningConfig"),
            Some(&json!({ "lambda": { "lambdaArn": case.lambda_arn } })),
            "case {case:?}: reported {reported:?}"
        );
        // AppFlow records WHO registered the connector and WHEN: both are the service's own,
        // so neither is read off the request, and both have to be there.
        assert!(
            member(&reported, "registeredBy").is_some_and(|by| by.starts_with("arn:aws:")),
            "case {case:?}: expected the principal that registered it, got {reported:?}"
        );
        assert!(
            reported.get("registeredAt").is_some(),
            "case {case:?}: expected the instant it was registered, got {reported:?}"
        );
    }

    // And the whole set appears in the listing of what this account registered.
    let listed = call(
        &router,
        DESCRIBE_CONNECTORS,
        &json!({ "connectorTypes": [CONNECTOR_TYPE_CUSTOM], "maxResults": 100 }),
    )
    .await;
    assert!(listed.is_ok(), "expected HTTP 200, got {listed:?}");
    let mut reported: Vec<String> = listed
        .get("connectors")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|detail| member(detail, "connectorLabel").map(str::to_string))
        .collect();
    reported.sort();
    let mut expected: Vec<String> = CASES.iter().map(|case| case.label.to_string()).collect();
    expected.sort();
    assert_eq!(
        reported, expected,
        "expected every registration in the listing, got {reported:?}"
    );
}

#[tokio::test]
async fn a_repeated_client_token_answers_with_the_first_registration() {
    let (router, engine) = appflow_with_engine();

    for case in CASES {
        let token = format!("token-for-{}", case.label);
        let first = call(
            &router,
            REGISTER_CONNECTOR,
            &registration_body(case, Some(&token)),
        )
        .await;
        assert!(
            first.is_ok(),
            "case {case:?}: expected HTTP 200, got {first:?}"
        );
        // The same request again, token and all: the retry is answered with what the first
        // call stored rather than with the conflict a second registration would raise.
        let retried = call(
            &router,
            REGISTER_CONNECTOR,
            &registration_body(case, Some(&token)),
        )
        .await;
        assert!(
            retried.is_ok(),
            "case {case:?}: expected the retry to be served, got {retried:?}"
        );
        assert_eq!(
            retried.string("connectorArn"),
            first.string("connectorArn"),
            "case {case:?}: the retry answered {:?} while the first call answered {:?}",
            retried.string("connectorArn"),
            first.string("connectorArn")
        );
    }

    // One registration per case, not two: a retry stored nothing new.
    let state = service_state(&*engine).expect("the AppFlow store is on this engine");
    let stored: Vec<String> = state.lock().registered_connectors.keys().cloned().collect();
    let mut expected: Vec<String> = CASES.iter().map(|case| case.label.to_string()).collect();
    expected.sort();
    assert_eq!(
        stored, expected,
        "after each registration was retried the account holds {stored:?}"
    );
}

#[tokio::test]
async fn a_client_token_reused_with_changed_input_is_refused() {
    let (router, engine) = appflow_with_engine();
    let first = &CASES[0];
    let token = "a-token-this-account-reuses";

    let answer = call(
        &router,
        REGISTER_CONNECTOR,
        &registration_body(first, Some(token)),
    )
    .await;
    assert!(answer.is_ok(), "expected HTTP 200, got {answer:?}");

    // One row per member of the request a retry can have changed: whichever it is, the token
    // belongs to a registration that differs from the one now asked for, which the contract
    // calls an error.
    let mut changed: Vec<(&str, Value)> = Vec::new();
    for case in &CASES[1..] {
        changed.push(("a different registration entirely", registration_body(case, Some(token))));
    }
    let mut other_description = registration_body(first, Some(token));
    other_description["description"] = json!("Something else entirely");
    changed.push(("a different description", other_description));
    let mut other_lambda = registration_body(first, Some(token));
    other_lambda["connectorProvisioningConfig"] =
        json!({ "lambda": { "lambdaArn": "arn:aws:lambda:us-east-1:000000000000:function:other" } });
    changed.push(("a different lambda", other_lambda));
    let mut no_provisioning_type = registration_body(first, Some(token));
    no_provisioning_type
        .as_object_mut()
        .expect("the body is an object")
        .remove("connectorProvisioningType");
    changed.push(("no provisioning type at all", no_provisioning_type));

    for (case, body) in &changed {
        let answer = call(&router, REGISTER_CONNECTOR, body).await;
        assert_eq!(
            answer.status, 409,
            "case {case}: expected the reused token to be refused, got {answer:?}"
        );
        assert_eq!(
            answer.error, "ConflictException",
            "case {case}: expected a ConflictException, got {answer:?}"
        );
        assert_eq!(
            answer.string("message"),
            idempotency_record_does_not_match_request(),
            "case {case}: refused with {:?}",
            answer.string("message")
        );
    }

    // Nothing the refused retries asked for was stored: the account still holds exactly the
    // registration the first call made.
    let state = service_state(&*engine).expect("the AppFlow store is on this engine");
    let stored: Vec<String> = state.lock().registered_connectors.keys().cloned().collect();
    assert_eq!(
        stored,
        vec![first.label.to_string()],
        "after the refused retries the account holds {stored:?}"
    );
}

#[tokio::test]
async fn a_label_the_account_already_holds_is_a_conflict() {
    let router = appflow();

    for case in CASES {
        let answer = call(&router, REGISTER_CONNECTOR, &registration_body(case, None)).await;
        assert!(
            answer.is_ok(),
            "case {case:?}: expected HTTP 200, got {answer:?}"
        );
        // A second registration under the same label, under a token of its own, is the
        // conflict: the label identifies one registration in the account.
        let again = call(
            &router,
            REGISTER_CONNECTOR,
            &registration_body(case, Some("a-token-of-its-own")),
        )
        .await;
        assert_eq!(
            again.status, 409,
            "case {case:?}: expected the second registration to conflict, got {again:?}"
        );
        assert_eq!(
            again.error, "ConflictException",
            "case {case:?}: expected a ConflictException, got {again:?}"
        );
        assert_eq!(
            again.string("message"),
            connector_label_already_exists(case.label),
            "case {case:?}: refused with {:?}",
            again.string("message")
        );
    }
}

#[tokio::test]
async fn a_request_that_names_no_connector_to_register_is_refused() {
    let (router, engine) = appflow_with_engine();

    let cases: Vec<(&str, Value)> = vec![
        (
            "no provisioning configuration at all, so no lambda to register",
            json!({ "connectorLabel": "AcmeCrm", "connectorProvisioningType": LAMBDA }),
        ),
        (
            "a provisioning configuration naming no lambda",
            json!({
                "connectorLabel": "AcmeCrm",
                "connectorProvisioningType": LAMBDA,
                "connectorProvisioningConfig": {},
            }),
        ),
        (
            "no label, so nothing identifies the registration",
            json!({
                "connectorProvisioningType": LAMBDA,
                "connectorProvisioningConfig": {
                    "lambda": { "lambdaArn": "arn:aws:lambda:us-east-1:000000000000:function:acme" }
                },
            }),
        ),
    ];

    for (case, body) in &cases {
        let answer = call(&router, REGISTER_CONNECTOR, body).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400, got {answer:?}"
        );
        assert_eq!(
            answer.error, "ValidationException",
            "case {case}: expected a ValidationException, got {answer:?}"
        );
    }

    let state = service_state(&*engine).expect("the AppFlow store is on this engine");
    let stored: Vec<String> = state.lock().registered_connectors.keys().cloned().collect();
    assert!(
        stored.is_empty(),
        "a refused request registered nothing, yet the account holds {stored:?}"
    );
}
