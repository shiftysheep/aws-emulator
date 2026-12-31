// SPDX-License-Identifier: CC0-1.0

//! WHO may reach the operations that act on a CUSTOM ACTION, driven end to end over the
//! real wire path (a restJson1 request through the multi-service router into the mounted
//! service), so what is asserted is what a client holding those credentials sees.
//!
//! THE RULE UNDER TEST: every operation that acts on a custom action evaluates the
//! identity-based IAM policies in force on the principal its credentials name against
//! `chatbot:<OperationName>` on the custom action the request NAMES, BEFORE it reads or
//! writes the chatbot store — a request no statement allows (IAM's default deny), or one
//! an explicit `Deny` covers, is answered HTTP 403 `AccessDeniedException` and changes
//! nothing, while a request a matching `Allow` covers reaches the operation's own answer.
//! The refusal names the principal, the action and the resource ARN the request addressed.
//!
//! The role, the user, their policies and the session live in the IAM and STS stores of
//! the SAME shared engine — the stores those services' own handlers write — so the
//! documents under test are the ones `iam:PutRolePolicy` stores and the principal a
//! refusal blames is the one `sts:GetCallerIdentity` answers for the key the request
//! signed with.
//!
//! The tables span what the rule generalises over: the operation (the create, the read,
//! the update, the delete and the two association calls, which is every call this service
//! serves that names a custom action), the document in force (none at all, another action
//! of this service, another service's actions, an explicit deny beside an allow, an allow
//! of exactly the action, of the whole service and of everything), the principal (an
//! assumed-role session, an IAM user's long-term access key and the account's own
//! published credential) and the resource an allow is scoped to (every resource, one
//! action, another action).
//!
//! THE CONDITION CONTEXT, which the tables below also span: a statement's `Condition` is
//! decided from the values the REQUEST carries, which are the tags the ADDRESSED resource
//! holds (`aws:ResourceTag/<key>`), the tags the request itself carries
//! (`aws:RequestTag/<key>`, `aws:TagKeys`) and the Region it was made in
//! (`aws:RequestedRegion`) — so a tag-scoped or region-scoped grant admits exactly the calls
//! IAM admits, and a guard written over the ABSENCE of a tag key decides rather than firing
//! on every call. A create carrying `Tags` is a tag-on-create, which needs the tagging action
//! beside the create's own.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_chatbot_wheatleyorchestration_20171011 as chatbot;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{post_as, Answer, OTHER_REGION, REGION};

/// The canonical emulator account id, spelled out so the test pins the ARN a client sees.
const ACCOUNT: &str = "000000000000";

/// The access key id of the account's own published credential: a key neither STS nor IAM
/// holds a record for, which is the position AWS account root credentials are in.
const ACCOUNT_KEY_ID: &str = crate::wire::DEFAULT_ACCESS_KEY_ID;

/// The access key id of the assumed-role session the role rows sign with.
const SESSION_KEY_ID: &str = "ASIAEXAMPLESESSION01";

/// The access key id of the IAM user's long-term key the user rows sign with.
const USER_KEY_ID: &str = "AKIAEXAMPLEUSERKEY01";

/// The role the session is assumed from, the session's own name, and the IAM user.
const ROLE: &str = "chatbot-operator";
const SESSION: &str = "chatbot-session";
const USER_NAME: &str = "chatbot-user";

/// The name of the inline policy the role and the user carry.
const POLICY_NAME: &str = "inline";

/// How long the seeded session lasts: an hour, STS's own default.
const SESSION_SECONDS: i32 = 3_600;

/// The custom action every row below addresses, and another one an allow can be scoped to
/// instead.
const ACTION_NAME: &str = "run-command";
const OTHER_ACTION_NAME: &str = "other-command";

/// The error code an authorization refusal names, and the status it answers with.
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";

/// A router serving this service beside the IAM and STS services, over ONE shared engine,
/// so the policies and the session the cases seed are the ones those services hold.
fn router_with_identity() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(chatbot::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// POST `body` to `path` signed with `access_key_id` — what names the principal the
/// request speaks for.
async fn call_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    path: &str,
    body: &Value,
) -> Answer {
    post_as(router, access_key_id, REGION, path, body).await
}

/// The principal ARN the seeded session speaks for — what a refusal must name.
fn session_arn() -> String {
    format!("arn:aws:sts::{ACCOUNT}:assumed-role/{ROLE}/{SESSION}")
}

/// The ARN the account holds the role under, which is the identity whose policies an
/// assumed-role session's request is judged on.
fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{ROLE}")
}

/// The IAM user's ARN, as IAM holds it and `sts:GetCallerIdentity` reports it.
fn user_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:user/{USER_NAME}")
}

/// A custom action is account-scoped, so its ARN carries an EMPTY region segment.
fn custom_action_arn(action_name: &str) -> String {
    format!("arn:aws:chatbot::{ACCOUNT}:custom-action/{action_name}")
}

/// Record the role and the assumed-role session [`SESSION_KEY_ID`] speaks for, as
/// `iam:CreateRole` and `sts:AssumeRole` record them. NO policy is attached.
fn given_session(engine: &Arc<engine::InMemoryEngine>) {
    let role_arn = role_arn();
    let iam_store = iam::service_state(&**engine).expect("the IAM store");
    iam_store.lock().roles.insert(
        iam::name_key(ROLE),
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: "/".to_string(),
            role_name: ROLE.to_string(),
            role_id: "AROAEXAMPLECHATBOTROLE".to_string(),
            arn: role_arn.clone(),
            create_date: ::aws_smithy_types::DateTime::from_secs(0),
            assume_role_policy_document: None,
            description: None,
            max_session_duration: None,
            max_signin_session_duration: None,
            permissions_boundary: None,
            tags: None,
            role_last_used: None,
            source_role_template: None,
        },
    );
    let vend = sts::NewSession {
        role_arn: Some(role_arn.clone()),
        ..sts::NewSession::new(
            sts::Identity {
                user_id: sts::role_id(&role_arn),
                account: ACCOUNT.to_string(),
                arn: session_arn(),
            },
            sts::SessionKind::AssumedRole,
            SESSION_SECONDS,
        )
    };
    let store = sts::service_state(&**engine).expect("the STS store");
    store
        .lock()
        .insert(vend.into_session(SESSION_KEY_ID, SystemTime::now()))
        .expect("the session is recorded");
}

/// Record the IAM user [`USER_KEY_ID`] belongs to, as `iam:CreateUser` and
/// `iam:CreateAccessKey` record one. NO policy is attached.
fn given_user_key(engine: &Arc<engine::InMemoryEngine>) {
    let minted = ::aws_smithy_types::DateTime::from_secs(0);
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    store.users.insert(
        iam::name_key(USER_NAME),
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::User {
            path: "/".to_string(),
            user_name: USER_NAME.to_string(),
            user_id: "AIDAEXAMPLECHATBOTUSER".to_string(),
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

/// One inline policy holding `document`, as `iam:PutRolePolicy` / `iam:PutUserPolicy`
/// store one.
fn inline(document: &Value) -> BTreeMap<String, iam::InlinePolicy> {
    BTreeMap::from([(
        iam::name_key(POLICY_NAME),
        iam::InlinePolicy {
            policy_name: POLICY_NAME.to_string(),
            policy_document: document.to_string(),
        },
    )])
}

/// Attach `document` to the role as its inline policy, replacing whatever it carried.
/// `None` takes every policy off it, as `iam:DeleteRolePolicy` does.
fn given_role_policy(engine: &Arc<engine::InMemoryEngine>, document: Option<&Value>) {
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    store.role_inline_policies.remove(&iam::name_key(ROLE));
    if let Some(document) = document {
        store
            .role_inline_policies
            .insert(iam::name_key(ROLE), inline(document));
    }
}

/// The same for the IAM user, as `iam:PutUserPolicy` / `iam:DeleteUserPolicy` do.
fn given_user_policy(engine: &Arc<engine::InMemoryEngine>, document: Option<&Value>) {
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    store.user_inline_policies.remove(&iam::name_key(USER_NAME));
    if let Some(document) = document {
        store
            .user_inline_policies
            .insert(iam::name_key(USER_NAME), inline(document));
    }
}

/// A policy allowing `actions` on `resource`.
fn allow_on(actions: Value, resource: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": resource }]
    })
}

/// A policy allowing `actions` on every resource.
fn allow(actions: Value) -> Value {
    allow_on(actions, json!("*"))
}

/// The six calls of this service that name a custom action: the operation (which is also
/// the IAM action's suffix), its path, and the request body addressing
/// [`ACTION_NAME`]'s action.
fn custom_action_calls() -> Vec<(&'static str, &'static str, Value)> {
    let arn = custom_action_arn(ACTION_NAME);
    let chat_configuration =
        format!("arn:aws:chatbot:{REGION}:{ACCOUNT}:chat-configuration/slack-channel/any");
    vec![
        (
            "CreateCustomAction",
            "/create-custom-action",
            json!({
                "ActionName": ACTION_NAME,
                "Definition": {"CommandText": "ssm list-documents"},
            }),
        ),
        (
            "GetCustomAction",
            "/get-custom-action",
            json!({"CustomActionArn": arn}),
        ),
        (
            "UpdateCustomAction",
            "/update-custom-action",
            json!({"CustomActionArn": arn, "Definition": {"CommandText": "ssm list-commands"}}),
        ),
        (
            "DeleteCustomAction",
            "/delete-custom-action",
            json!({"CustomActionArn": arn}),
        ),
        (
            "AssociateToConfiguration",
            "/associate-to-configuration",
            json!({"Resource": arn, "ChatConfiguration": chat_configuration}),
        ),
        (
            "DisassociateFromConfiguration",
            "/disassociate-from-configuration",
            json!({"Resource": arn, "ChatConfiguration": chat_configuration}),
        ),
    ]
}

/// The refusal IAM words for a request no identity-based policy allows.
fn default_deny(principal: &str, operation: &str, resource: &str) -> String {
    let action = format!("chatbot:{operation}");
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         because no identity-based policy allows the {action} action"
    )
}

#[tokio::test]
async fn a_principal_no_identity_policy_allows_is_denied_and_changes_nothing() {
    let (router, engine) = router_with_identity();
    given_session(&engine);

    // Each row is a document in force on the role, none of which allows the calls below:
    // no policy at all, another action of this service, another service's actions, an
    // allow of exactly the action but scoped to ANOTHER custom action, and an explicit
    // deny beside an allow of everything.
    let rows: Vec<(&str, Option<Value>, bool)> = vec![
        ("no policy at all", None, false),
        (
            "another action of this service",
            Some(allow(json!("chatbot:DescribeSlackChannelConfigurations"))),
            false,
        ),
        (
            "another service's actions",
            Some(allow(json!("s3:*"))),
            false,
        ),
        (
            "the action, scoped to another custom action",
            Some(allow_on(
                json!("chatbot:*"),
                json!(custom_action_arn(OTHER_ACTION_NAME)),
            )),
            false,
        ),
        (
            "an explicit deny beside an allow of everything",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [
                    { "Effect": "Allow", "Action": "*", "Resource": "*" },
                    { "Effect": "Deny", "Action": "chatbot:*", "Resource": "*" },
                ]
            })),
            true,
        ),
    ];

    for (case, document, explicit) in &rows {
        given_role_policy(&engine, document.as_ref());
        for (operation, path, body) in custom_action_calls() {
            let answer = call_as(&router, SESSION_KEY_ID, path, &body).await;
            assert_eq!(
                answer.status, 403,
                "case {case:?} on {operation}: expected HTTP 403, got {} with {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.code(),
                ACCESS_DENIED_EXCEPTION,
                "case {case:?} on {operation}: expected {ACCESS_DENIED_EXCEPTION}, got {}",
                answer.body
            );
            let expected = if *explicit {
                format!(
                    "User: {} is not authorized to perform: chatbot:{operation} on resource: \
                     {} with an explicit deny in an identity-based policy",
                    session_arn(),
                    custom_action_arn(ACTION_NAME)
                )
            } else {
                default_deny(
                    &session_arn(),
                    operation,
                    &custom_action_arn(ACTION_NAME),
                )
            };
            assert_eq!(
                answer.message(),
                expected,
                "case {case:?} on {operation}: expected IAM's wording, got {}",
                answer.body
            );
        }
    }

    // Nothing the denied creates asked for exists: the account's own credential, which
    // this gate does not bound, reads the store back empty.
    let read = call_as(
        &router,
        ACCOUNT_KEY_ID,
        "/get-custom-action",
        &json!({"CustomActionArn": custom_action_arn(ACTION_NAME)}),
    )
    .await;
    assert_eq!(
        read.status, 404,
        "a denied create must create nothing, got {} with {}",
        read.status, read.body
    );
    let listed = call_as(&router, ACCOUNT_KEY_ID, "/list-custom-actions", &json!({})).await;
    assert_eq!(
        listed.status, 200,
        "the listing answers 200, got {} with {}",
        listed.status, listed.body
    );
    assert_eq!(
        listed.body.get("CustomActions"),
        Some(&json!([])),
        "a denied create must leave the account holding no custom action, got {}",
        listed.body
    );
}

#[tokio::test]
async fn a_principal_an_identity_policy_allows_reaches_the_operation() {
    let (router, engine) = router_with_identity();
    given_session(&engine);

    // Each row is a document that DOES allow the create below, differing in how widely:
    // exactly the action, the action in another case (IAM compares action names
    // case-insensitively), every action of this service, every action at all, and the
    // action scoped to the very ARN the create mints.
    let rows: Vec<(&str, Value)> = vec![
        (
            "exactly the action",
            allow(json!("chatbot:CreateCustomAction")),
        ),
        (
            "the action in another case",
            allow(json!("CHATBOT:createcustomaction")),
        ),
        ("every action of this service", allow(json!("chatbot:*"))),
        ("every action at all", allow(json!("*"))),
        (
            "the action scoped to the ARNs this create mints",
            // A wildcard over the account's custom-action ARNs: each row below mints its
            // own action name, so this is the scoped form that covers them.
            allow_on(
                json!("chatbot:CreateCustomAction"),
                json!(custom_action_arn(&format!("{ACTION_NAME}-*"))),
            ),
        ),
    ];

    for (index, (case, document)) in rows.iter().enumerate() {
        given_role_policy(&engine, Some(document));
        // A fresh action name per row, so each row's create is a create and not a
        // conflict with the row before it.
        let action_name = format!("{ACTION_NAME}-{index}");
        let answer = call_as(
            &router,
            SESSION_KEY_ID,
            "/create-custom-action",
            &json!({
                "ActionName": action_name,
                "Definition": {"CommandText": "ssm list-documents"},
            }),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: an allowed create is served, got {} with {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body.get("CustomActionArn").and_then(Value::as_str),
            Some(custom_action_arn(&action_name).as_str()),
            "case {case:?}: expected the minted ARN, got {}",
            answer.body
        );
    }
}

#[tokio::test]
async fn every_kind_of_principal_is_judged_on_the_policies_in_force_on_it() {
    let (router, engine) = router_with_identity();
    given_session(&engine);
    given_user_key(&engine);

    // (case, the key the request signs with, the principal a refusal names, whether it is
    // refused with no policy in force). The account's own published credential holds no
    // IAM policies, which is the position root credentials are in, so this gate does not
    // bound it; an IAM user's long-term key and an assumed-role session are both judged
    // on the documents the IAM store holds for them.
    let principals: [(&str, &str, String, bool); 3] = [
        (
            "an assumed-role session",
            SESSION_KEY_ID,
            session_arn(),
            true,
        ),
        ("an IAM user's long-term key", USER_KEY_ID, user_arn(), true),
        (
            "the account's own published credential",
            ACCOUNT_KEY_ID,
            format!("arn:aws:iam::{ACCOUNT}:root"),
            false,
        ),
    ];

    for (index, (case, key_id, principal, refused)) in principals.iter().enumerate() {
        given_role_policy(&engine, None);
        given_user_policy(&engine, None);
        let action_name = format!("principal-{index}");
        let body = json!({
            "ActionName": action_name,
            "Definition": {"CommandText": "ssm list-documents"},
        });
        let answer = call_as(&router, key_id, "/create-custom-action", &body).await;
        if *refused {
            assert_eq!(
                answer.status, 403,
                "case {case:?}: expected HTTP 403, got {} with {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.message(),
                default_deny(
                    principal,
                    "CreateCustomAction",
                    &custom_action_arn(&action_name)
                ),
                "case {case:?}: expected the refusal to name this principal, got {}",
                answer.body
            );
        } else {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the create to be served, got {} with {}",
                answer.status, answer.body
            );
        }

        // Granting the action to the identity in force lifts the refusal, so the decision
        // tracks the stored documents and not the kind of credential. A fresh name, so a
        // call the gate did not bound the first time is still a create here.
        let grant = allow(json!("chatbot:CreateCustomAction"));
        given_role_policy(&engine, Some(&grant));
        given_user_policy(&engine, Some(&grant));
        let granted = call_as(
            &router,
            key_id,
            "/create-custom-action",
            &json!({
                "ActionName": format!("{action_name}-granted"),
                "Definition": {"CommandText": "ssm list-documents"},
            }),
        )
        .await;
        assert_eq!(
            granted.status, 200,
            "case {case:?}: an allowed create is served, got {} with {}",
            granted.status, granted.body
        );
    }
}

/// The tag key the condition-scoped rows below are written over, and the two values two
/// different custom actions carry for it.
const TAG_KEY: &str = "tier";
const GRANTED_TIER: &str = "gold";
const OTHER_TIER: &str = "silver";

/// What a row expects the emulator to answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The call reaches the operation, which answers it.
    Served,
    /// No statement allows it: IAM's default deny, worded around the named action.
    DefaultDeny,
    /// A statement explicitly denies it.
    ExplicitDeny,
}

/// A policy allowing every action of this service on every resource, but only where
/// `condition` holds.
fn allow_under(condition: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": "chatbot:*",
            "Resource": "*",
            "Condition": condition,
        }]
    })
}

/// A policy allowing every action of this service and DENYING `actions` where `condition`
/// holds — the guard shape a tag-scoped or region-scoped refusal is written as. A `Deny`
/// whose condition does not hold refuses nothing, so the allow beside it is what the call
/// is then served by.
fn allow_all_but_deny_under(actions: Value, condition: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            { "Effect": "Allow", "Action": "chatbot:*", "Resource": "*" },
            {
                "Effect": "Deny",
                "Action": actions,
                "Resource": "*",
                "Condition": condition,
            },
        ]
    })
}

/// A policy allowing every action of this service and DENYING `actions` outright.
fn allow_all_but_deny(actions: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            { "Effect": "Allow", "Action": "chatbot:*", "Resource": "*" },
            { "Effect": "Deny", "Action": actions, "Resource": "*" },
        ]
    })
}

/// The refusal IAM words for a request a statement explicitly denies.
fn explicit_deny(principal: &str, operation: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: chatbot:{operation} on resource: \
         {resource} with an explicit deny in an identity-based policy"
    )
}

/// Create the custom action `action_name` carrying `TAG_KEY` = `tag_value`, as the account's
/// own published credential — the caller this gate does not bound — so the rows below read a
/// store the IAM documents under test had no part in filling.
async fn given_tagged_action(router: &MultiServiceRouter, action_name: &str, tag_value: &str) {
    let created = call_as(
        router,
        ACCOUNT_KEY_ID,
        "/create-custom-action",
        &json!({
            "ActionName": action_name,
            "Definition": {"CommandText": "ssm list-documents"},
            "Tags": [{"TagKey": TAG_KEY, "TagValue": tag_value}],
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "seeding {action_name:?}: expected the create to be served, got {} with {}",
        created.status, created.body
    );
}

/// Assert that `answer` is what `expected` says a call to `operation` on `resource` gets.
fn assert_outcome(case: &str, operation: &str, answer: &Answer, expected: Outcome, resource: &str) {
    match expected {
        Outcome::Served => assert_eq!(
            answer.status, 200,
            "case {case:?} on {operation}: expected the call to be served, got {} with {}",
            answer.status, answer.body
        ),
        Outcome::DefaultDeny | Outcome::ExplicitDeny => {
            assert_eq!(
                answer.status, 403,
                "case {case:?} on {operation}: expected HTTP 403, got {} with {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.code(),
                ACCESS_DENIED_EXCEPTION,
                "case {case:?} on {operation}: expected {ACCESS_DENIED_EXCEPTION}, got {}",
                answer.body
            );
            let message = if expected == Outcome::ExplicitDeny {
                explicit_deny(&session_arn(), operation, resource)
            } else {
                default_deny(&session_arn(), operation, resource)
            };
            assert_eq!(
                answer.message(),
                message,
                "case {case:?} on {operation}: expected IAM's wording, got {}",
                answer.body
            );
        }
    }
}

/// The calls that address ONE custom action by ARN and read it: the operation (which is also
/// the IAM action's suffix), its path and the body addressing `action_name`'s action. Two
/// operations that name the resource under two different members, so a rule about the
/// addressed resource is asserted on both.
fn reads_of(action_name: &str) -> Vec<(&'static str, &'static str, Value)> {
    let arn = custom_action_arn(action_name);
    vec![
        (
            "GetCustomAction",
            "/get-custom-action",
            json!({"CustomActionArn": arn}),
        ),
        (
            "ListTagsForResource",
            "/list-tags-for-resource",
            json!({"ResourceARN": arn}),
        ),
    ]
}

#[tokio::test]
async fn a_condition_over_resource_tags_is_decided_from_the_tags_the_addressed_action_holds() {
    let (router, engine) = router_with_identity();
    given_session(&engine);
    // Two actions carrying two different values for one tag key, and a third carrying no tag
    // at all, so a clause over that key is decided against three different answers.
    given_tagged_action(&router, ACTION_NAME, GRANTED_TIER).await;
    given_tagged_action(&router, OTHER_ACTION_NAME, OTHER_TIER).await;
    let untagged = "untagged-command";
    let created = call_as(
        &router,
        ACCOUNT_KEY_ID,
        "/create-custom-action",
        &json!({
            "ActionName": untagged,
            "Definition": {"CommandText": "ssm list-documents"},
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "seeding the untagged action: expected the create to be served, got {} with {}",
        created.status, created.body
    );

    // (case, the document in force on the role, the action addressed, the outcome). The rows
    // span the operators a tag clause is written with, both effects, and — for each — an
    // action whose tags satisfy the clause and one whose tags do not.
    let rows: Vec<(&str, Value, &str, Outcome)> = vec![
        (
            "an allow scoped to the tag value the action carries",
            allow_under(json!({"StringEquals": {format!("aws:ResourceTag/{TAG_KEY}"): GRANTED_TIER}})),
            ACTION_NAME,
            Outcome::Served,
        ),
        (
            "an allow scoped to a tag value another action carries",
            allow_under(json!({"StringEquals": {format!("aws:ResourceTag/{TAG_KEY}"): GRANTED_TIER}})),
            OTHER_ACTION_NAME,
            Outcome::DefaultDeny,
        ),
        (
            "an allow scoped to a tag value, on an action carrying no such tag",
            allow_under(json!({"StringEquals": {format!("aws:ResourceTag/{TAG_KEY}"): GRANTED_TIER}})),
            untagged,
            Outcome::DefaultDeny,
        ),
        (
            "an allow scoped to a tag value by prefix",
            allow_under(json!({"StringLike": {format!("aws:ResourceTag/{TAG_KEY}"): "gol*"}})),
            ACTION_NAME,
            Outcome::Served,
        ),
        (
            "an allow scoped to every tag value but one",
            allow_under(
                json!({"StringNotEquals": {format!("aws:ResourceTag/{TAG_KEY}"): OTHER_TIER}}),
            ),
            ACTION_NAME,
            Outcome::Served,
        ),
        (
            "an allow scoped to the actions that carry the key at all",
            allow_under(json!({"Null": {format!("aws:ResourceTag/{TAG_KEY}"): "false"}})),
            ACTION_NAME,
            Outcome::Served,
        ),
        (
            "an allow scoped to the actions that carry the key at all, on one that does not",
            allow_under(json!({"Null": {format!("aws:ResourceTag/{TAG_KEY}"): "false"}})),
            untagged,
            Outcome::DefaultDeny,
        ),
        (
            "a deny guarded by the ABSENCE of the key, on an action that carries it",
            allow_all_but_deny_under(
                json!("chatbot:*"),
                json!({"Null": {format!("aws:ResourceTag/{TAG_KEY}"): "true"}}),
            ),
            ACTION_NAME,
            Outcome::Served,
        ),
        (
            "a deny guarded by the ABSENCE of the key, on an action that carries none",
            allow_all_but_deny_under(
                json!("chatbot:*"),
                json!({"Null": {format!("aws:ResourceTag/{TAG_KEY}"): "true"}}),
            ),
            untagged,
            Outcome::ExplicitDeny,
        ),
        (
            "a deny scoped to one tag value, on the action carrying it",
            allow_all_but_deny_under(
                json!("chatbot:*"),
                json!({"StringEquals": {format!("aws:ResourceTag/{TAG_KEY}"): OTHER_TIER}}),
            ),
            OTHER_ACTION_NAME,
            Outcome::ExplicitDeny,
        ),
        (
            "a deny scoped to one tag value, on an action carrying another",
            allow_all_but_deny_under(
                json!("chatbot:*"),
                json!({"StringEquals": {format!("aws:ResourceTag/{TAG_KEY}"): OTHER_TIER}}),
            ),
            ACTION_NAME,
            Outcome::Served,
        ),
    ];

    for (case, document, action_name, expected) in &rows {
        given_role_policy(&engine, Some(document));
        for (operation, path, body) in reads_of(action_name) {
            let answer = call_as(&router, SESSION_KEY_ID, path, &body).await;
            assert_outcome(
                case,
                operation,
                &answer,
                *expected,
                &custom_action_arn(action_name),
            );
        }
    }
}

/// One row of the region table: the case, the condition the grant carries, and whether each
/// region's call is served under it.
type RegionRow = (&'static str, Value, Vec<(&'static str, bool)>);

#[tokio::test]
async fn a_grant_conditioned_on_the_requested_region_is_effective_only_in_that_region() {
    let (router, engine) = router_with_identity();
    given_session(&engine);
    given_tagged_action(&router, ACTION_NAME, GRANTED_TIER).await;

    // (case, the condition the grant carries, what each region answers). `OTHER_REGION` is
    // another region of the same `us-` family, so a prefix clause covers both and an equality
    // clause covers one.
    let rows: Vec<RegionRow> = vec![
        (
            "the one region the grant names",
            json!({"StringEquals": {"aws:RequestedRegion": REGION}}),
            vec![(REGION, true), (OTHER_REGION, false)],
        ),
        (
            "either of the two regions the grant names",
            json!({"StringEquals": {"aws:RequestedRegion": [REGION, OTHER_REGION]}}),
            vec![(REGION, true), (OTHER_REGION, true)],
        ),
        (
            "every region whose name the grant matches by prefix",
            json!({"StringLike": {"aws:RequestedRegion": "us-*"}}),
            vec![(REGION, true), (OTHER_REGION, true)],
        ),
        (
            "every region but the one the grant names",
            json!({"StringNotEquals": {"aws:RequestedRegion": REGION}}),
            vec![(REGION, false), (OTHER_REGION, true)],
        ),
        (
            "a region no call here is made in",
            json!({"StringEquals": {"aws:RequestedRegion": "eu-west-1"}}),
            vec![(REGION, false), (OTHER_REGION, false)],
        ),
    ];

    // The calls: one that names no custom action at all, and two that address one of them —
    // so the rule is asserted whether or not the request names a resource.
    let arn = custom_action_arn(ACTION_NAME);
    let calls: Vec<(&str, &str, Value)> = vec![
        ("ListCustomActions", "/list-custom-actions", json!({})),
        (
            "GetCustomAction",
            "/get-custom-action",
            json!({"CustomActionArn": arn}),
        ),
        (
            "ListTagsForResource",
            "/list-tags-for-resource",
            json!({"ResourceARN": arn}),
        ),
    ];

    for (case, condition, regions) in &rows {
        given_role_policy(&engine, Some(&allow_under(condition.clone())));
        for (region, served) in regions {
            for (operation, path, body) in &calls {
                // The listing names no single custom action, so it is judged against — and
                // its refusal names — the ARN of every custom action in the Region the call
                // was made in, which is the shape AWS's own recorded refusal of this call
                // carries (see `state::custom_actions_arn`); the other two name the
                // Region-less ARN of the action they addressed, which is the shape a stored
                // action carries.
                let resource = if *operation == "ListCustomActions" {
                    format!("arn:aws:chatbot:{region}:{ACCOUNT}:custom-action/*")
                } else {
                    arn.clone()
                };
                let answer = post_as(&router, SESSION_KEY_ID, region, path, body).await;
                let expected = if *served {
                    Outcome::Served
                } else {
                    Outcome::DefaultDeny
                };
                assert_outcome(
                    &format!("{case} in {region}"),
                    operation,
                    &answer,
                    expected,
                    &resource,
                );
            }
        }
    }
}

#[tokio::test]
async fn a_tagged_create_needs_the_tagging_action_beside_the_create() {
    let (router, engine) = router_with_identity();
    given_session(&engine);

    // (case, the document in force on the role, whether the create carries tags, the outcome,
    // the action a refusal names). The rows span which of the two permissions the principal
    // holds, and both ways the tagging one can be withheld.
    let rows: Vec<(&str, Value, bool, Outcome, &str)> = vec![
        (
            "the create alone, carrying tags",
            allow(json!("chatbot:CreateCustomAction")),
            true,
            Outcome::DefaultDeny,
            "TagResource",
        ),
        (
            "the create alone, carrying no tag",
            allow(json!("chatbot:CreateCustomAction")),
            false,
            Outcome::Served,
            "CreateCustomAction",
        ),
        (
            "the create and the tagging action, carrying tags",
            allow(json!(["chatbot:CreateCustomAction", "chatbot:TagResource"])),
            true,
            Outcome::Served,
            "CreateCustomAction",
        ),
        (
            "every action of this service, carrying tags",
            allow(json!("chatbot:*")),
            true,
            Outcome::Served,
            "CreateCustomAction",
        ),
        (
            "every action with the tagging one explicitly denied, carrying tags",
            allow_all_but_deny(json!("chatbot:TagResource")),
            true,
            Outcome::ExplicitDeny,
            "TagResource",
        ),
        (
            "the tagging action alone, carrying tags",
            allow(json!("chatbot:TagResource")),
            true,
            Outcome::DefaultDeny,
            "CreateCustomAction",
        ),
    ];

    for (index, (case, document, tagged, expected, refused_action)) in rows.iter().enumerate() {
        given_role_policy(&engine, Some(document));
        let action_name = format!("tag-on-create-{index}");
        let mut body = json!({
            "ActionName": action_name,
            "Definition": {"CommandText": "ssm list-documents"},
        });
        if *tagged {
            body["Tags"] = json!([{"TagKey": TAG_KEY, "TagValue": GRANTED_TIER}]);
        }
        let answer = call_as(&router, SESSION_KEY_ID, "/create-custom-action", &body).await;
        assert_outcome(
            case,
            refused_action,
            &answer,
            *expected,
            &custom_action_arn(&action_name),
        );

        // What the account holds afterwards: a refused create must store nothing, and a
        // served tagged create must read back with its tags through the implemented reads.
        let read = call_as(
            &router,
            ACCOUNT_KEY_ID,
            "/get-custom-action",
            &json!({"CustomActionArn": custom_action_arn(&action_name)}),
        )
        .await;
        let expected_status = if *expected == Outcome::Served { 200 } else { 404 };
        assert_eq!(
            read.status, expected_status,
            "case {case:?}: expected the store to answer HTTP {expected_status} for the \
             action, got {} with {}",
            read.status, read.body
        );
        if *expected == Outcome::Served {
            let tags = call_as(
                &router,
                ACCOUNT_KEY_ID,
                "/list-tags-for-resource",
                &json!({"ResourceARN": custom_action_arn(&action_name)}),
            )
            .await;
            let expected_tags = if *tagged {
                json!([{"TagKey": TAG_KEY, "TagValue": GRANTED_TIER}])
            } else {
                json!([])
            };
            assert_eq!(
                tags.body.get("Tags"),
                Some(&expected_tags),
                "case {case:?}: expected the stored tags to be {expected_tags}, got {}",
                tags.body
            );
        }
    }
}
