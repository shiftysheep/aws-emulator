// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a resource policy ATTACHED to a secret has to be made of,
//! driven over the wire through the router and read back through `GetResourcePolicy`.
//!
//! The rules under test:
//!
//! * a resource policy decides permissions on one resource of ONE service, so its statements
//!   may name only the wildcard or an action of this service's own namespace; a document
//!   naming an action of any other service is refused `MalformedPolicyDocumentException` with
//!   the sentence for that element, and attaches nothing;
//! * a statement is made of the elements the policy language requires — the effect it states,
//!   the actions it covers, the principals it applies to and the resources it governs — and a
//!   document leaving any of them out is refused for the missing ELEMENT, while a document
//!   that is no policy at all is refused for its SYNTAX;
//! * WHICH effect a statement states is read without case, so a document stating one of the
//!   two effects the language defines in any case is attached — and the attached document is
//!   reported with that effect in the case the language writes it in, the attach storing the
//!   document this service parsed rather than the caller's bytes;
//! * a refused attach stores nothing: the secret carries the document it carried before, and
//!   a secret that carried none still reports none.
//!
//! Every test is a TABLE over the class its rule generalises: the namespace an action names,
//! the element it is named under, the number of actions in it, which element a statement
//! leaves out, and the case an effect is stated in.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_secretsmanager_secretsmanager::state::{
    ACTION_OUTSIDE_SERVICE_MESSAGE, DEFAULT_RESOURCE_POLICY_NAME, MISSING_POLICY_ELEMENT_MESSAGE,
};
use service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 header naming `secretsmanager` in `us-west-2`; the router routes on the credential
/// scope and the emulator verifies signatures only when an authenticator is registered, which
/// this harness does not do.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-west-2/secretsmanager/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=deadbeef";

/// A fresh emulator holding only this service, over its own engine.
fn emulator() -> MultiServiceRouter {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(EmulatedService::new(engine));
    router
}

/// Send one `awsJson1_1` request and return its status and JSON body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("secretsmanager.{operation}"))
        .header("authorization", AUTHORIZATION)
        .body(bytes::Bytes::from(
            // A write that stores a value creates a version the caller has to name; see
            // `secret_client_request_token::with_staked_version`.
            serde_json::to_vec(&crate::secret_client_request_token::with_staked_version(
                operation, body,
            ))
            .expect("the request body is serializable"),
        ))
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Send one request that must succeed, and return its body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    let (status, parsed) = call(router, operation, &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {operation}, got {status} with body {parsed}"
    );
    parsed
}

/// Send one request that must be refused, and return its wire error code and message.
async fn refusal(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    case: &str,
) -> (String, String) {
    let (status, parsed) = call(router, operation, &body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a 400 client error from {operation}, got {status} with body \
         {parsed}"
    );
    let raw = parsed
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no __type in error body {parsed}"));
    let code = raw.split('#').next_back().unwrap_or(raw).to_string();
    let message = parsed
        .get("message")
        .or_else(|| parsed.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no message in error body {parsed}"))
        .to_string();
    (code, message)
}

/// Create a secret and return its ARN.
async fn create(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let created = ok(
        router,
        "CreateSecret",
        json!({"Name": name, "SecretString": "s3cret"}),
        case,
    )
    .await;
    created
        .get("ARN")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no ARN in {created}"))
        .to_string()
}

/// The `ResourcePolicy` a read reports, absent when the secret carries no document.
async fn attached(router: &MultiServiceRouter, name: &str, case: &str) -> Option<String> {
    let read = ok(router, "GetResourcePolicy", json!({"SecretId": name}), case).await;
    read.get("ResourcePolicy")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// A one-statement document naming `action` under the element `element`, granting to the
/// account this emulator serves, rendered through `serde_json` so it is a document the
/// service has to parse rather than one it can match on.
fn document_naming(element: &str, action: Value) -> String {
    let account = engine::emulator_account_id();
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{account}:root")},
            element: action,
            "Resource": "*",
        }]
    })
    .to_string()
}

/// A resource policy may name the wildcard or an action of this service, and nothing else.
///
/// The rows span the NAMESPACE the action names (this service's, another service's, none at
/// all), the case it is written in, the wildcards an action may carry, which ELEMENT names it
/// (`Action` and its complement) and how many actions it carries — the namespaces and the
/// wildcard being the policy language's own reading of an action value
/// (`smithy_query(query="service_info")` names this service's `arnNamespace`, which is the
/// namespace its actions are published under).
#[tokio::test]
async fn an_attached_policy_names_only_this_services_actions() {
    // (case, element, action, refused)
    let rows: Vec<(&str, &str, Value, bool)> = vec![
        ("the wildcard", "Action", json!("*"), false),
        (
            "one action of this service",
            "Action",
            json!("secretsmanager:GetSecretValue"),
            false,
        ),
        (
            "every action of this service",
            "Action",
            json!("secretsmanager:*"),
            false,
        ),
        (
            "an action name carrying a wildcard",
            "Action",
            json!("secretsmanager:Get*"),
            false,
        ),
        (
            "this service's namespace in another case",
            "Action",
            json!("SECRETSMANAGER:DescribeSecret"),
            false,
        ),
        (
            "three actions of this service",
            "Action",
            json!([
                "secretsmanager:GetSecretValue",
                "secretsmanager:DescribeSecret",
                "secretsmanager:ListSecretVersionIds"
            ]),
            false,
        ),
        (
            "this service's actions under the complement element",
            "NotAction",
            json!("secretsmanager:DeleteSecret"),
            false,
        ),
        (
            "an action of another service",
            "Action",
            json!("s3:GetObject"),
            true,
        ),
        (
            "every action of another service",
            "Action",
            json!("kms:*"),
            true,
        ),
        (
            "another service's action beside two of this service's",
            "Action",
            json!([
                "secretsmanager:GetSecretValue",
                "iam:PassRole",
                "secretsmanager:DescribeSecret"
            ]),
            true,
        ),
        (
            "another service's action under the complement element",
            "NotAction",
            json!("s3:PutObject"),
            true,
        ),
        (
            "an action prefaced by no service at all",
            "Action",
            json!("GetSecretValue"),
            true,
        ),
    ];

    let router = emulator();
    let name = "policy-action-namespace";
    create(&router, name, "setup").await;
    // A refused attach must leave the secret carrying no document at all, so nothing is
    // attached before the first row runs; an accepted one is read back and then removed.
    for (case, element, action, refused) in &rows {
        let document = document_naming(element, action.clone());
        let body = json!({"SecretId": name, "ResourcePolicy": &document});
        if *refused {
            let (code, message) = refusal(&router, "PutResourcePolicy", body, case).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (
                    "MalformedPolicyDocumentException",
                    ACTION_OUTSIDE_SERVICE_MESSAGE
                ),
                "case {case:?}: expected the action-element refusal, got {code} {message:?}"
            );
            let read = attached(&router, name, case).await;
            assert_eq!(
                read, None,
                "case {case:?}: a refused attach must store nothing, got {read:?}"
            );
            continue;
        }
        let answered = ok(&router, "PutResourcePolicy", body, case).await;
        assert_eq!(
            answered.get("PolicyName").and_then(Value::as_str),
            Some(DEFAULT_RESOURCE_POLICY_NAME),
            "case {case:?}: expected the attach to report the default policy name, got \
             {answered}"
        );
        let read = attached(&router, name, case).await;
        assert!(
            read.as_deref()
                .is_some_and(|reported| reported.contains("Statement")),
            "case {case:?}: expected the attached document to be read back, got {read:?}"
        );
        // Leave the secret carrying nothing again, so the next refused row is seen to
        // attach nothing rather than to have left this document in place.
        ok(
            &router,
            "DeleteResourcePolicy",
            json!({"SecretId": name}),
            case,
        )
        .await;
    }
}

/// A one-statement document stating `effect`, with every other element a statement is made of
/// present.
fn document_stating(effect: Value) -> String {
    let account = engine::emulator_account_id();
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Principal": {"AWS": format!("arn:aws:iam::{account}:root")},
            "Action": "secretsmanager:GetSecretValue",
            "Resource": "*",
        }]
    })
    .to_string()
}

/// WHICH of the two effects the policy language defines a statement states is read without
/// case, and the attached document reports it in the language's own case.
///
/// The rows span the case the effect is written in (the language's own, lower, upper, mixed)
/// for both effects, and the values that state neither.
#[tokio::test]
async fn a_statement_states_its_effect_without_case() {
    // (case, effect, the effect the read reports, or None when the document is refused)
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        ("the language's own case", json!("Allow"), Some("Allow")),
        ("lower case", json!("allow"), Some("Allow")),
        ("upper case", json!("ALLOW"), Some("Allow")),
        ("mixed case", json!("aLLoW"), Some("Allow")),
        ("a deny in the language's own case", json!("Deny"), Some("Deny")),
        ("a deny in lower case", json!("deny"), Some("Deny")),
        ("a deny in upper case", json!("DENY"), Some("Deny")),
        ("an effect the language does not define", json!("Maybe"), None),
        ("an effect that is not a string", json!(true), None),
        ("an effect naming nothing", json!(""), None),
    ];

    let router = emulator();
    let name = "policy-effect-case";
    create(&router, name, "setup").await;

    for (case, effect, reported) in &rows {
        let document = document_stating(effect.clone());
        let body = json!({"SecretId": name, "ResourcePolicy": &document});
        let Some(reported) = reported else {
            let (code, message) = refusal(&router, "PutResourcePolicy", body, case).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (
                    "MalformedPolicyDocumentException",
                    MISSING_POLICY_ELEMENT_MESSAGE
                ),
                "case {case:?}: expected the missing-element refusal, got {code} {message:?}"
            );
            continue;
        };
        ok(&router, "PutResourcePolicy", body, case).await;
        let read = attached(&router, name, case).await;
        let expected = format!("\"Effect\" : \"{reported}\"");
        assert!(
            read.as_deref().is_some_and(|text| text.contains(&expected)),
            "case {case:?}: expected the read to report {expected:?}, got {read:?}"
        );
    }
}

/// A statement that leaves out an element it is made of is refused for that element, a
/// statement naming no principal and a document that is no policy at all for their syntax —
/// on the attaching channel, before anything is stored.
///
/// The rows span WHICH element the statement leaves out (the effect, the actions, the
/// principals, the resources, the statements themselves), each left out of a document whose
/// other elements are present, and the ways a text is no policy document at all.
#[tokio::test]
async fn a_statement_leaving_out_an_element_is_refused_for_that_element() {
    let account = engine::emulator_account_id();
    let principal = json!({"AWS": format!("arn:aws:iam::{account}:root")});
    // A statement carrying exactly these members, so each row leaves out one of them.
    let statement = |members: Vec<(&str, Value)>| {
        let mut statement = serde_json::Map::new();
        for (element, value) in members {
            statement.insert(element.to_string(), value);
        }
        json!({"Version": "2012-10-17", "Statement": [Value::Object(statement)]}).to_string()
    };
    let complete = vec![
        ("Effect", json!("Allow")),
        ("Principal", principal.clone()),
        ("Action", json!("secretsmanager:GetSecretValue")),
        ("Resource", json!("*")),
    ];
    let without = |left_out: &str| {
        statement(
            complete
                .iter()
                .filter(|(element, _)| *element != left_out)
                .map(|(element, value)| (*element, value.clone()))
                .collect(),
        )
    };

    // (case, document, the sentence it is refused with, or None when it attaches)
    let rows: Vec<(&str, String, Option<&str>)> = vec![
        ("every element a statement is made of", statement(complete.clone()), None),
        (
            "the complements, which name the same elements",
            statement(vec![
                ("Effect", json!("Deny")),
                ("NotPrincipal", principal.clone()),
                ("NotAction", json!("secretsmanager:DeleteSecret")),
                ("NotResource", json!("*")),
            ]),
            None,
        ),
        ("no effect", without("Effect"), Some(MISSING_POLICY_ELEMENT_MESSAGE)),
        ("no principal", without("Principal"), Some(SYNTAX_ERROR_MESSAGE)),
        ("no action", without("Action"), Some(MISSING_POLICY_ELEMENT_MESSAGE)),
        ("no resource", without("Resource"), Some(MISSING_POLICY_ELEMENT_MESSAGE)),
        (
            "an action element naming nothing",
            statement(vec![
                ("Effect", json!("Allow")),
                ("Principal", principal.clone()),
                ("Action", json!([])),
                ("Resource", json!("*")),
            ]),
            Some(MISSING_POLICY_ELEMENT_MESSAGE),
        ),
        (
            "a resource element naming nothing",
            statement(vec![
                ("Effect", json!("Allow")),
                ("Principal", principal.clone()),
                ("Action", json!("secretsmanager:GetSecretValue")),
                ("Resource", json!([])),
            ]),
            Some(MISSING_POLICY_ELEMENT_MESSAGE),
        ),
        (
            "no statement at all",
            json!({"Version": "2012-10-17"}).to_string(),
            Some(MISSING_POLICY_ELEMENT_MESSAGE),
        ),
        (
            "text that is no policy document",
            "not a policy".to_string(),
            Some(SYNTAX_ERROR_MESSAGE),
        ),
        (
            "a policy-language version that does not exist",
            json!({
                "Version": "2020-01-01",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": principal,
                    "Action": "secretsmanager:GetSecretValue",
                    "Resource": "*",
                }]
            })
            .to_string(),
            Some(SYNTAX_ERROR_MESSAGE),
        ),
    ];

    let router = emulator();
    let name = "policy-statement-elements";
    create(&router, name, "setup").await;

    for (case, document, refused_with) in &rows {
        let body = json!({"SecretId": name, "ResourcePolicy": document});
        match refused_with {
            None => {
                ok(&router, "PutResourcePolicy", body, case).await;
                ok(
                    &router,
                    "DeleteResourcePolicy",
                    json!({"SecretId": name}),
                    case,
                )
                .await;
            }
            Some(expected) => {
                let (code, message) = refusal(&router, "PutResourcePolicy", body, case).await;
                assert_eq!(
                    (code.as_str(), message.as_str()),
                    ("MalformedPolicyDocumentException", *expected),
                    "case {case:?}: expected the refusal {expected:?}, got {code} {message:?}"
                );
                let read = attached(&router, name, case).await;
                assert_eq!(
                    read, None,
                    "case {case:?}: a refused attach must store nothing, got {read:?}"
                );
            }
        }
    }
}

/// The one sentence this service says about a document that is no policy document at all,
/// which an attach tells from a policy whose statements leave an element out.
const SYNTAX_ERROR_MESSAGE: &str = "This resource policy contains a syntax error.";

/// WHICH channel requires the resources a statement governs: the ATTACH does, and the
/// validating channel answers the checks that operation documents, so a document whose
/// statement names no resource is refused by one and reported on by the other.
///
/// The rows span the resource element (named, left out, named under the complement) for the
/// same document on both channels, so the difference is pinned rather than implied.
#[tokio::test]
async fn the_resource_element_is_required_where_a_document_is_attached() {
    let account = engine::emulator_account_id();
    let statement = |members: Vec<(&str, Value)>| {
        let mut statement = serde_json::Map::new();
        statement.insert("Effect".to_string(), json!("Allow"));
        statement.insert(
            "Principal".to_string(),
            json!({"AWS": format!("arn:aws:iam::{account}:root")}),
        );
        statement.insert("Action".to_string(), json!("secretsmanager:GetSecretValue"));
        for (element, value) in members {
            statement.insert(element.to_string(), value);
        }
        json!({"Version": "2012-10-17", "Statement": [Value::Object(statement)]}).to_string()
    };

    // (case, document, refused by the attach)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "a statement naming the resources it governs",
            statement(vec![("Resource", json!("*"))]),
            false,
        ),
        (
            "a statement naming them under the complement",
            statement(vec![("NotResource", json!("*"))]),
            false,
        ),
        ("a statement naming none", statement(Vec::new()), true),
    ];

    let router = emulator();
    let name = "policy-resource-element";
    create(&router, name, "setup").await;

    for (case, document, refused_by_the_attach) in &rows {
        // The validating channel answers the document: it reports the checks that operation
        // documents, and the resource element is not one of them, so it passes either way.
        let reported = ok(
            &router,
            "ValidateResourcePolicy",
            json!({"SecretId": name, "ResourcePolicy": document}),
            case,
        )
        .await;
        assert_eq!(
            (
                reported.get("PolicyValidationPassed").and_then(Value::as_bool),
                reported
                    .get("ValidationErrors")
                    .and_then(Value::as_array)
                    .map(Vec::len)
            ),
            (Some(true), Some(0)),
            "case {case:?}: expected the validating channel to pass the document with no \
             reported check, got {reported}"
        );

        let body = json!({"SecretId": name, "ResourcePolicy": document});
        if *refused_by_the_attach {
            let (code, message) = refusal(&router, "PutResourcePolicy", body, case).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (
                    "MalformedPolicyDocumentException",
                    MISSING_POLICY_ELEMENT_MESSAGE
                ),
                "case {case:?}: expected the attach to refuse the missing element, got {code} \
                 {message:?}"
            );
            let read = attached(&router, name, case).await;
            assert_eq!(
                read, None,
                "case {case:?}: a refused attach must store nothing, got {read:?}"
            );
            continue;
        }
        ok(&router, "PutResourcePolicy", body, case).await;
        assert!(
            attached(&router, name, case).await.is_some(),
            "case {case:?}: expected the attached document to be read back"
        );
        ok(
            &router,
            "DeleteResourcePolicy",
            json!({"SecretId": name}),
            case,
        )
        .await;
    }
}

/// A router serving this service beside IAM, over ONE shared engine, so the identities a
/// policy's principals are resolved against are the ones IAM holds.
fn router_with_iam() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    (router, engine)
}

/// Record a role of this account, as `iam:CreateRole` records one.
fn given_role(engine: &Arc<engine::InMemoryEngine>, role_name: &str) {
    let iam = service_com_amazonaws_iam_awsidentitymanagementv20100508::state::service_state(
        &**engine,
    )
    .expect("the IAM store");
    let account = engine::emulator_account_id();
    iam.lock().roles.insert(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::state::name_key(role_name),
        service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: "/".to_string(),
            role_name: role_name.to_string(),
            role_id: "AROAEXAMPLEPOLICYGRANTEE".to_string(),
            arn: format!("arn:aws:iam::{account}:role/{role_name}"),
            create_date: aws_smithy_types::DateTime::from_secs(0),
            assume_role_policy_document: None,
            description: None,
            max_session_duration: None,
            permissions_boundary: None,
            tags: None,
            role_last_used: None,
            max_signin_session_duration: None,
            source_role_template: None,
        },
    );
}

/// A statement grants to an identity that EXISTS: a principal naming an identity this
/// account's IAM holds nothing under is refused for the principal, and attaches nothing.
///
/// The rows span what the principal names — a role this account holds, a role it does not, an
/// identity of another account (whose IAM this emulator is not the one to ask), the account's
/// own root and the wildcard — and the element naming it.
#[tokio::test]
async fn a_statement_grants_to_an_identity_that_exists() {
    let account = engine::emulator_account_id();
    let (router, engine) = router_with_iam();
    given_role(&engine, "secret-reader");

    // (case, principal element, principal, refused)
    let rows: Vec<(&str, &str, Value, bool)> = vec![
        (
            "a role this account holds",
            "Principal",
            json!({"AWS": format!("arn:aws:iam::{account}:role/secret-reader")}),
            false,
        ),
        (
            "the account's own root",
            "Principal",
            json!({"AWS": format!("arn:aws:iam::{account}:root")}),
            false,
        ),
        ("the wildcard", "Principal", json!("*"), false),
        (
            "a role of another account",
            "Principal",
            json!({"AWS": "arn:aws:iam::210987654321:role/secret-reader"}),
            false,
        ),
        (
            "a role this account holds nothing under",
            "Principal",
            json!({"AWS": format!("arn:aws:iam::{account}:role/no-such-reader")}),
            true,
        ),
        (
            "a user this account holds nothing under, under the complement element",
            "NotPrincipal",
            json!({"AWS": format!("arn:aws:iam::{account}:user/no-such-user")}),
            true,
        ),
    ];

    let name = "policy-grantee-resolution";
    create(&router, name, "setup").await;

    for (case, element, principal, refused) in &rows {
        let mut statement = serde_json::Map::new();
        statement.insert("Effect".to_string(), json!("Allow"));
        statement.insert((*element).to_string(), principal.clone());
        statement.insert("Action".to_string(), json!("secretsmanager:GetSecretValue"));
        statement.insert("Resource".to_string(), json!("*"));
        let document = json!({
            "Version": "2012-10-17",
            "Statement": [Value::Object(statement)],
        })
        .to_string();
        let body = json!({"SecretId": name, "ResourcePolicy": &document});
        if *refused {
            let (code, message) = refusal(&router, "PutResourcePolicy", body, case).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (
                    "MalformedPolicyDocumentException",
                    UNSUPPORTED_PRINCIPAL_MESSAGE
                ),
                "case {case:?}: expected the unsupported-principal refusal, got {code} \
                 {message:?}"
            );
            let read = attached(&router, name, case).await;
            assert_eq!(
                read, None,
                "case {case:?}: a refused attach must store nothing, got {read:?}"
            );
            continue;
        }
        ok(&router, "PutResourcePolicy", body, case).await;
        let read = attached(&router, name, case).await;
        assert!(
            read.is_some(),
            "case {case:?}: expected the attached document to be read back, got {read:?}"
        );
        ok(
            &router,
            "DeleteResourcePolicy",
            json!({"SecretId": name}),
            case,
        )
        .await;
    }
}

/// The one sentence this service says about a document naming a principal it cannot grant to.
const UNSUPPORTED_PRINCIPAL_MESSAGE: &str =
    "This resource policy contains an unsupported principal.";
