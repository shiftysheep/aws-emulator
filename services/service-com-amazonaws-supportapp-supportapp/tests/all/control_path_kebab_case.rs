// SPDX-License-Identifier: CC0-1.0

//! The resource an authorization decision is taken against is the operation's OWN modelled
//! `@http` URI, driven end to end over the wire for operations whose names differ in how many
//! words they carry — so the one conversion every operation's resource ARN is built from is
//! pinned through the operations themselves and not only through the function.
//!
//! THE RULE UNDER TEST: an action of this API is performed on
//! `arn:aws:supportapp:<region>:<account>:/control/<the-operation-name-in-kebab-case>`, which
//! is the path the model binds the operation to (`smithy_query(query="digest")`). A policy
//! that allows the action on exactly that ARN therefore covers the call, and one that allows
//! it only on ANOTHER operation's URI does not — which is what a request whose resource ARN
//! were spelled differently could not tell apart.
//!
//! Every URI below is written out as the model spells it rather than derived, so the test
//! states the modelled path instead of re-deriving it the way the code under test does.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_supportapp_supportapp::state::action_for;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, and so the Region in every resource ARN the
/// decision is made about.
const REGION: &str = "us-west-2";

/// The access key id the IAM user's long-term key is held under, and the user it belongs to.
const USER_KEY_ID: &str = "AKIAEXAMPLEUSERKEY02";
const USER_NAME: &str = "support-app-path-user";

/// The name of the inline policy the user carries.
const POLICY_NAME: &str = "inline";

/// The Slack ids and the alias the request bodies carry. No row depends on anything being
/// stored: the decision is taken before the store is reached.
const TEAM_ID: &str = "T012ABCDEFG";
const ALIAS: &str = "support-app";

/// Operations whose names differ in how many words the conversion has to split them into,
/// with the URI the model binds each one to (`smithy_query(query="digest")`) and a request
/// body the model accepts.
fn rows() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("GetAccountAlias", "/control/get-account-alias", json!({})),
        (
            "PutAccountAlias",
            "/control/put-account-alias",
            json!({ "accountAlias": ALIAS }),
        ),
        (
            "ListSlackChannelConfigurations",
            "/control/list-slack-channel-configurations",
            json!({}),
        ),
        (
            "RegisterSlackWorkspaceForOrganization",
            "/control/register-slack-workspace-for-organization",
            json!({ "teamId": TEAM_ID }),
        ),
    ]
}

/// A router serving this service beside the IAM service over ONE shared engine, so the policy
/// a case puts in force is the one IAM's own store holds.
fn router() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are not what this test is about; the access key id in the credential scope is
    // still what names the principal.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_supportapp_supportapp::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    (router, engine)
}

/// The IAM user's ARN, as IAM holds it — what a refusal names as the principal.
fn user_arn() -> String {
    format!(
        "arn:aws:iam::{}:user/{USER_NAME}",
        engine::emulator_account_id()
    )
}

/// Record the IAM user [`USER_KEY_ID`] belongs to, as `iam:CreateUser` and
/// `iam:CreateAccessKey` record one.
fn given_user(engine: &Arc<engine::InMemoryEngine>) {
    let minted = aws_smithy_types::DateTime::from_secs(0);
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    store.users.insert(
        iam::name_key(USER_NAME),
        service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::User {
            path: "/".to_string(),
            user_name: USER_NAME.to_string(),
            user_id: "AIDAEXAMPLEPATHUSER01".to_string(),
            arn: user_arn(),
            create_date: minted,
            password_last_used: None,
            permissions_boundary: None,
            tags: None,
        },
    );
    store.access_keys.insert(
        USER_KEY_ID.to_string(),
        iam::AccessKeyRecord {
            user_key: iam::name_key(USER_NAME),
            status: iam::ACCESS_KEY_ACTIVE_STATUS.to_string(),
            create_date: minted,
        },
    );
}

/// Put an inline policy allowing `action` on exactly `resource` in force on the user, as
/// `iam:PutUserPolicy` stores one.
fn given_user_policy(engine: &Arc<engine::InMemoryEngine>, action: &str, resource: &str) {
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": action, "Resource": resource }],
    })
    .to_string();
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    store.user_inline_policies.insert(
        iam::name_key(USER_NAME),
        BTreeMap::from([(
            iam::name_key(POLICY_NAME),
            iam::InlinePolicy {
                policy_name: POLICY_NAME.to_string(),
                policy_document: document,
            },
        )]),
    );
}

/// Call one operation of this service, signed with the user's long-term key.
async fn call(router: &MultiServiceRouter, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("http://localhost{uri}"))
        .header("host", format!("supportapp.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential={USER_KEY_ID}/20260101/{REGION}/supportapp/aws4_request, \
                 SignedHeaders=host, Signature=deadbeef"
            ),
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("serialize body"),
        ))
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The resource ARN an action on `uri` is performed on, spelled out as this service's ARN
/// namespace, the account the emulator presents and the modelled URI.
fn resource_arn(uri: &str) -> String {
    format!(
        "arn:aws:supportapp:{REGION}:{}:{uri}",
        engine::emulator_account_id()
    )
}

#[tokio::test]
async fn a_policy_scoped_to_the_modelled_uri_covers_the_call() {
    for (operation, uri, body) in rows() {
        let (router, engine) = router();
        given_user(&engine);
        given_user_policy(&engine, &action_for(operation), &resource_arn(uri));

        let (status, response) = call(&router, uri, &body).await;
        assert_ne!(
            status, 403,
            "case {operation:?}: expected the operation's own answer for a policy scoped to \
             {uri:?}, got HTTP {status} / {response}"
        );
    }
}

#[tokio::test]
async fn a_policy_scoped_to_another_operations_uri_does_not() {
    let rows = rows();
    for (operation, uri, body) in &rows {
        // Another row's modelled URI, which is the same ARN but for the path.
        let (_, other_uri, _) = rows
            .iter()
            .find(|(name, _, _)| name != operation)
            .expect("another operation to scope the policy to");
        let (router, engine) = router();
        given_user(&engine);
        given_user_policy(&engine, &action_for(operation), &resource_arn(other_uri));

        let (status, response) = call(&router, uri, body).await;
        assert_eq!(
            status, 403,
            "case {operation:?}: expected HTTP 403 for a policy scoped to {other_uri:?}, got \
             HTTP {status} / {response}"
        );
        let message = response
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("<none>")
            .to_string();
        let expected = format!("on resource: {} ", resource_arn(uri));
        assert!(
            message.contains(&expected),
            "case {operation:?}: expected the refusal to name {expected:?}, got {message:?}"
        );
    }
}
