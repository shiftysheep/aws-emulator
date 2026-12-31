// SPDX-License-Identifier: CC0-1.0

//! IAM authorization of the User Notifications API, over its restJson1 wire.
//!
//! THE RULE UNDER TEST: every request to this service is a signed call, and such a call is
//! served only to a caller whose identity-based IAM policies allow THAT operation's own
//! action (`notifications:<OperationName>`) on the resource the request addresses — the
//! notification-configuration ARN the request names, wherever the model binds it (a URI
//! label, a query member, a request document), and IAM's any-resource wildcard for a
//! request that addresses no resource of this service (the account-wide listings, the
//! create, the organization calls). Every other caller is refused HTTP 403 under the error
//! code `AccessDeniedException` — a service-common error of this model — with IAM's own
//! sentence, BEFORE the operation reads or writes anything: so a refused reader learns
//! nothing about what the account holds (not even whether the resource it named exists), a
//! refused tag write leaves the stored tag set as it was, and the authorization refusal is
//! told apart from the not-found refusal a PERMITTED caller gets for an ARN the service
//! does not hold.
//!
//! This is a CROSS-SERVICE rule and only a cross-service suite can pin it: the principals
//! below are made with IAM's and STS's OWN operations over the same engine (`CreateUser` +
//! `PutUserPolicy` + `CreateAccessKey`, `CreateRole` + `PutRolePolicy` + `AssumeRole`), so
//! the documents this service decides on are the ones those services wrote and the
//! principal a refusal blames is the identity STS reports for the credential that signed.
//!
//! The rows vary what the rule generalises over: the OPERATION asked for (a reporting and
//! a mutating one of each addressing form — no resource, a URI label, a query member, a
//! request document), what the principal's policies say (nothing at all, another action of
//! this service, every action of another service, an explicit `Deny` beside an `Allow` of
//! exactly the action, an `Allow` of exactly the action, of the action in another letter
//! case, of this whole service and of everything), the kind of principal (an assumed-role
//! session, an IAM user's long-term access key, the account's own published credential),
//! the resource an `Allow` is scoped to (everything, exactly this configuration, another
//! configuration) and the Region a `Condition` over `aws:RequestedRegion` names against
//! the Region the call is signed for.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_notifications_notifications::service::authorization::{
    any_resource, ACTION_PREFIX,
};

use crate::query_wire::{element, form_encode};

/// The Region the calls below are signed for unless a row names another one. User
/// Notifications ARNs carry no Region, so this names the credential scope the request
/// presents — which is what `aws:RequestedRegion` answers with.
const REGION: &str = "us-east-1";

/// Another Region, for the rows that decide a `Condition` over `aws:RequestedRegion`.
const OTHER_REGION: &str = "eu-west-1";

/// The access-key id standing for the account's own published credential: neither STS nor
/// IAM holds a record for it, so it resolves to the account's ambient identity, which holds
/// no IAM policies — the position AWS account root credentials are in.
const ACCOUNT_KEY: &str = "EMULATORTESTKEY12345";

/// The wire name and status of the refusal the authorization step answers with.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// A well-formed `NotificationConfigurationArn` this emulator never minted: the account's
/// own partition and id, with the 27-character id segment the model's `@pattern` fixes.
const UNMINTED_CONFIGURATION_ID: &str = "abcdefghijklmnopqrstuvwxyz0";

/// The code and the whole sentence a PERMITTED caller is refused an ARN the service does
/// not hold with — the shared resource-tagging plane's own, which `ListTagsForResource`
/// answers (see `services/service-com-amazonaws-notifications-notifications/src/state.rs`).
const NOT_FOUND: &str = "NotFoundException";
const NOT_FOUND_MESSAGE: &str = "Resource was not found";

/// One answer, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    /// The wire error code, which restJson1 carries in the body's `__type`.
    fn error_code(&self) -> String {
        self.body["__type"].as_str().unwrap_or("<none>").to_string()
    }

    /// The `message` the error document carries.
    fn message(&self) -> String {
        self.body["message"].as_str().unwrap_or_default().to_string()
    }
}

/// A principal a call is signed as: the access key id it presents, and the ARN a refusal
/// must blame it by — what `sts:GetCallerIdentity` reports for that key.
#[derive(Debug)]
struct Principal {
    access_key_id: String,
    arn: String,
}

/// A SigV4 `Authorization` header whose credential scope names `service` in `region`. The
/// signature is never checked — the router here runs with request authentication off — and
/// the access key id is what resolves the caller's identity.
fn authorization(access_key_id: &str, service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0"
    )
}

/// The emulator these rows drive: User Notifications beside the IAM and STS services the
/// principals and their policies are made with, on ONE engine, as `core/router/src/lib.rs`
/// mounts them.
fn build_router() -> MultiServiceRouter {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_notifications_notifications::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// One User Notifications call: restJson1 under this service's credential scope, routed by
/// method and path, signed with `access_key_id` for `region`.
async fn notifications_in(
    router: &MultiServiceRouter,
    access_key_id: &str,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> Reply {
    let payload = match body {
        Some(value) => Bytes::from(serde_json::to_vec(value).expect("the body serializes")),
        None => Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("notifications.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            authorization(access_key_id, ACTION_PREFIX, region),
        )
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let body = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    Reply { status, body }
}

/// The same call in [`REGION`].
async fn notifications(
    router: &MultiServiceRouter,
    access_key_id: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> Reply {
    notifications_in(router, access_key_id, REGION, method, uri, body).await
}

/// One awsQuery call to IAM or STS, signed with the account's own credential, which must
/// succeed: these are the suite's setup legs.
async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, String)],
) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            authorization(ACCOUNT_KEY, signing_name, REGION),
        )
        .body(Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {action:?}: the setup call must succeed, got {status} with {text}"
    );
    text
}

/// Create an IAM user carrying `policy` as its inline policy (none at all when `policy` is
/// `None`), mint a long-term access key for it, and answer that key id with the user's own
/// ARN.
async fn user(router: &MultiServiceRouter, user_name: &str, policy: Option<&str>) -> Principal {
    let created = query(
        router,
        "iam",
        "2010-05-08",
        "CreateUser",
        &[("UserName", user_name.to_string())],
    )
    .await;
    let arn = element(&created, "Arn");
    if let Some(policy) = policy {
        query(
            router,
            "iam",
            "2010-05-08",
            "PutUserPolicy",
            &[
                ("UserName", user_name.to_string()),
                ("PolicyName", "inline".to_string()),
                ("PolicyDocument", policy.to_string()),
            ],
        )
        .await;
    }
    let minted = query(
        router,
        "iam",
        "2010-05-08",
        "CreateAccessKey",
        &[("UserName", user_name.to_string())],
    )
    .await;
    Principal {
        access_key_id: element(&minted, "AccessKeyId"),
        arn,
    }
}

/// Create an IAM role carrying `policy` as its inline policy (none at all when `policy` is
/// `None`), assume it through STS, and answer the session's access key id with the session
/// ARN.
async fn assumed_role(
    router: &MultiServiceRouter,
    role_name: &str,
    policy: Option<&str>,
) -> Principal {
    let account = engine::emulator_account_id();
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{account}:root") },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    if let Some(policy) = policy {
        query(
            router,
            "iam",
            "2010-05-08",
            "PutRolePolicy",
            &[
                ("RoleName", role_name.to_string()),
                ("PolicyName", "inline".to_string()),
                ("PolicyDocument", policy.to_string()),
            ],
        )
        .await;
    }
    let assumed = query(
        router,
        "sts",
        "2011-06-15",
        "AssumeRole",
        &[
            (
                "RoleArn",
                format!("arn:aws:iam::{account}:role/{role_name}"),
            ),
            ("RoleSessionName", "probe".to_string()),
        ],
    )
    .await;
    Principal {
        access_key_id: element(&assumed, "AccessKeyId"),
        arn: element(&assumed, "Arn"),
    }
}

/// A policy document whose one statement allows `action` on `resource`.
fn allow(action: &Value, resource: &Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": action, "Resource": resource }],
    })
    .to_string()
}

/// Percent-encode one URI path segment the way an SDK encodes a non-greedy `@httpLabel`:
/// an ARN's `:` and `/` must not be read as segment structure.
fn label(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// Create one notification configuration with the account's own credential and answer its
/// ARN: the resource the resource-scoped rows address.
async fn given_configuration(router: &MultiServiceRouter, name: &str) -> String {
    let created = notifications(
        router,
        ACCOUNT_KEY,
        "POST",
        "/notification-configurations",
        Some(&json!({ "name": name, "description": "a configuration under test" })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {name:?}: the account's own create must succeed, got {created:?}"
    );
    created.body["arn"]
        .as_str()
        .expect("CreateNotificationConfiguration answers an arn")
        .to_string()
}

/// One request a row asks for: the operation's own name (what the action is built from),
/// the call it is made with, and the resource clause its refusal must carry.
struct Asked {
    operation: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The resource the request ADDRESSES, or `None` for one that addresses no resource of
    /// this service — whose refusal states no resource clause.
    addressed: Option<String>,
    /// The status a SERVED call answers with.
    served_status: u16,
}

/// The requests the table holds every policy row to: one per addressing form the model
/// uses, reporting and mutating. Source:
/// `smithy_query(query="digest",model_path="services/service-com-amazonaws-notifications-notifications/smithy-model/com-amazonaws-notifications-notifications.json")`,
/// whose `common_errors` carry `AccessDeniedException` for every one of them.
fn asked_for(configuration: &str) -> Vec<Asked> {
    let encoded = label(configuration);
    vec![
        Asked {
            operation: "ListNotificationHubs",
            method: "GET",
            uri: "/notification-hubs".to_string(),
            body: None,
            addressed: None,
            served_status: 200,
        },
        Asked {
            operation: "ListNotificationConfigurations",
            method: "GET",
            uri: "/notification-configurations".to_string(),
            body: None,
            addressed: None,
            served_status: 200,
        },
        Asked {
            operation: "GetNotificationConfiguration",
            method: "GET",
            uri: format!("/notification-configurations/{encoded}"),
            body: None,
            addressed: Some(configuration.to_string()),
            served_status: 200,
        },
        Asked {
            operation: "ListTagsForResource",
            method: "GET",
            uri: format!("/tags/{encoded}"),
            body: None,
            addressed: Some(configuration.to_string()),
            served_status: 200,
        },
        Asked {
            operation: "ListChannels",
            method: "GET",
            uri: format!("/channels?notificationConfigurationArn={encoded}"),
            body: None,
            addressed: Some(configuration.to_string()),
            served_status: 200,
        },
        Asked {
            operation: "TagResource",
            method: "POST",
            uri: format!("/tags/{encoded}"),
            body: Some(json!({ "tags": { "team": "platform" } })),
            addressed: Some(configuration.to_string()),
            served_status: 204,
        },
        Asked {
            operation: "CreateEventRule",
            method: "POST",
            uri: "/event-rules".to_string(),
            body: Some(json!({
                "notificationConfigurationArn": configuration,
                "source": "aws.ec2",
                "eventType": "EC2 Instance State-change Notification",
                "regions": [REGION],
            })),
            addressed: Some(configuration.to_string()),
            served_status: 201,
        },
    ]
}

/// `body` with the one member a repeated create must differ in varied by `attempt`: an
/// `EventRule` is unique per `(configuration, source, eventType)`, so the SAME create body
/// sent for a second permitted row would be refused as a conflict rather than served. Every
/// other request of the table is idempotent and is sent as written.
fn varied(body: Option<&Value>, attempt: usize) -> Option<Value> {
    let mut body = body.cloned()?;
    if let Some(event_type) = body.get_mut("eventType") {
        let stated = event_type.as_str().unwrap_or_default();
        *event_type = json!(format!("{stated} {attempt}"));
    }
    Some(body)
}

/// Which of IAM's refusals a row expects, and the clause the sentence closes with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    /// The default deny of a request no statement allows.
    DefaultDeny,
    /// The explicit deny of a request a `Deny` statement covers.
    ExplicitDeny,
}

impl Refusal {
    fn reason(self, action: &str) -> String {
        match self {
            Self::DefaultDeny => {
                format!("because no identity-based policy allows the {action} action")
            }
            Self::ExplicitDeny => "with an explicit deny in an identity-based policy".to_string(),
        }
    }
}

/// The whole sentence a refusal of `action` on `addressed` must state. A request that
/// names no ARN of this service is judged against — and blamed for — every resource of the
/// kind its API is about.
fn refusal_message(
    principal: &str,
    operation: &str,
    addressed: Option<&str>,
    region: &str,
    how: Refusal,
) -> String {
    let action = format!("{ACTION_PREFIX}:{operation}");
    let resource = match addressed {
        Some(resource) => resource.to_string(),
        None => any_resource(operation, region),
    };
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} {}",
        how.reason(&action)
    )
}

/// Assert that `reply` is the authorization refusal of `operation` on `addressed`, as a
/// call made in `region` states it.
fn assert_refused_in(
    case: &str,
    reply: &Reply,
    principal: &str,
    operation: &str,
    addressed: Option<&str>,
    region: &str,
    how: Refusal,
) {
    assert_eq!(
        reply.status, ACCESS_DENIED_STATUS,
        "case {case:?}: an unauthorized call is refused {ACCESS_DENIED_STATUS}, got {reply:?}"
    );
    assert_eq!(
        reply.error_code(),
        ACCESS_DENIED,
        "case {case:?}: that refusal is an {ACCESS_DENIED}, got {reply:?}"
    );
    let expected = refusal_message(principal, operation, addressed, region, how);
    assert_eq!(
        reply.message(),
        expected,
        "case {case:?}: expected IAM's sentence {expected:?}, got {:?}",
        reply.message()
    );
}

/// The same for a call made in [`REGION`].
fn assert_refused(
    case: &str,
    reply: &Reply,
    principal: &str,
    operation: &str,
    addressed: Option<&str>,
    how: Refusal,
) {
    assert_refused_in(case, reply, principal, operation, addressed, REGION, how);
}

/// RULE: every operation of this service is served only to a caller whose identity-based
/// policies allow `notifications:<OperationName>` on the resource the request addresses;
/// an explicit `Deny` beats any `Allow`, and a caller no readable statement allows falls to
/// IAM's default deny.
#[tokio::test]
async fn a_notifications_call_is_served_only_where_a_policy_allows_the_action() {
    let router = build_router();
    let configuration = given_configuration(&router, "AuthorizedConfig").await;
    let other = given_configuration(&router, "OtherConfig").await;

    for (index, asked) in asked_for(&configuration).into_iter().enumerate() {
        let action = format!("{ACTION_PREFIX}:{}", asked.operation);
        // (case, the document in force on the role, which refusal the call then meets)
        let rows: Vec<(&str, Option<String>, Option<Refusal>)> = vec![
            ("no policy at all", None, Some(Refusal::DefaultDeny)),
            (
                "an allow of another action of this service",
                Some(allow(
                    &json!(format!("{ACTION_PREFIX}:DeleteNotificationConfiguration")),
                    &json!("*"),
                )),
                Some(Refusal::DefaultDeny),
            ),
            (
                "an allow of every action of another service",
                Some(allow(&json!("sns:*"), &json!("*"))),
                Some(Refusal::DefaultDeny),
            ),
            (
                "an allow scoped to ANOTHER configuration",
                Some(allow(&json!(action.clone()), &json!(other.clone()))),
                // An action that addresses no resource of this service is judged against
                // IAM's any-resource wildcard, which an ARN-scoped statement never covers.
                Some(Refusal::DefaultDeny),
            ),
            (
                "an explicit deny of this whole service beside an allow of exactly this action",
                Some(
                    json!({
                        "Version": "2012-10-17",
                        "Statement": [
                            { "Effect": "Allow", "Action": action.clone(), "Resource": "*" },
                            {
                                "Effect": "Deny",
                                "Action": format!("{ACTION_PREFIX}:*"),
                                "Resource": "*",
                            },
                        ],
                    })
                    .to_string(),
                ),
                Some(Refusal::ExplicitDeny),
            ),
            (
                "an allow of exactly this action",
                Some(allow(&json!(action.clone()), &json!("*"))),
                None,
            ),
            (
                // IAM compares action names case-insensitively, so the spelling of the
                // allow is not what decides the request.
                "an allow of this action spelled in lower case",
                Some(allow(&json!(action.to_lowercase()), &json!("*"))),
                None,
            ),
            (
                "an allow of every action of this service",
                Some(allow(&json!(format!("{ACTION_PREFIX}:*")), &json!("*"))),
                None,
            ),
            ("an allow of every action", Some(allow(&json!("*"), &json!("*"))), None),
        ];

        for (policy_index, (policy_case, document, expected)) in rows.into_iter().enumerate() {
            let case = format!("{} with {policy_case}", asked.operation);
            let role = format!("reader-{index}-{policy_index}");
            let principal = assumed_role(&router, &role, document.as_deref()).await;
            let reply = notifications(
                &router,
                &principal.access_key_id,
                asked.method,
                &asked.uri,
                varied(asked.body.as_ref(), policy_index).as_ref(),
            )
            .await;
            match expected {
                Some(how) => assert_refused(
                    &case,
                    &reply,
                    &principal.arn,
                    asked.operation,
                    asked.addressed.as_deref(),
                    how,
                ),
                None => assert_eq!(
                    reply.status, asked.served_status,
                    "case {case:?}: an allowed call reaches the operation's own answer, got \
                     {reply:?}"
                ),
            }
        }
    }
}

/// RULE: the decision is taken on the policies of the principal the request's credential
/// speaks for, whichever kind of credential that is — an assumed-role session, an IAM
/// user's long-term key, or the account's own published credential, which holds no IAM
/// policies and is served.
#[tokio::test]
async fn every_kind_of_credential_is_judged_on_its_own_principals_policies() {
    let router = build_router();
    let configuration = given_configuration(&router, "PrincipalKinds").await;
    let read = format!("/notification-configurations/{}", label(&configuration));
    let action = format!("{ACTION_PREFIX}:GetNotificationConfiguration");
    let granting = allow(&json!(action.clone()), &json!(configuration.clone()));

    // (case, the principal, whether its policies allow the read)
    let principals = vec![
        (
            "an IAM user carrying no policy",
            user(&router, "notifications-stranger", None).await,
            false,
        ),
        (
            "an IAM user whose inline policy allows exactly this read",
            user(&router, "notifications-reader", Some(&granting)).await,
            true,
        ),
        (
            "an assumed-role session carrying no policy",
            assumed_role(&router, "notifications-stranger-role", None).await,
            false,
        ),
        (
            "an assumed-role session whose role allows exactly this read",
            assumed_role(&router, "notifications-reader-role", Some(&granting)).await,
            true,
        ),
    ];

    for (case, principal, allowed) in principals {
        let reply = notifications(&router, &principal.access_key_id, "GET", &read, None).await;
        if allowed {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: an allowed read answers 200, got {reply:?}"
            );
            assert_eq!(
                reply.body["arn"].as_str(),
                Some(configuration.as_str()),
                "case {case:?}: the read reports the configuration it was asked for, got {reply:?}"
            );
        } else {
            assert_refused(
                case,
                &reply,
                &principal.arn,
                "GetNotificationConfiguration",
                Some(&configuration),
                Refusal::DefaultDeny,
            );
        }
    }

    // The account's own published credential holds no IAM policies at all and is served.
    let reply = notifications(&router, ACCOUNT_KEY, "GET", &read, None).await;
    assert_eq!(
        reply.status, 200,
        "case \"the account's own credential\": it holds no IAM policies and is served, got \
         {reply:?}"
    );
}

/// RULE: a `Condition` over `aws:RequestedRegion` is decided against the Region the request
/// was made in — the Region of the endpoint the caller addressed — so the same policy and
/// the same call are served in one Region and refused in another.
#[tokio::test]
async fn a_requested_region_condition_is_decided_against_the_region_the_call_was_made_in() {
    let router = build_router();
    let action = format!("{ACTION_PREFIX}:ListNotificationHubs");

    // (case, the Region the allow names, the Regions the call is served in)
    let rows: Vec<(&str, &str, &str, bool)> = vec![
        ("the call's own Region", REGION, REGION, true),
        ("another Region", REGION, OTHER_REGION, false),
        ("the other Region named by the allow", OTHER_REGION, OTHER_REGION, true),
        ("the other Region not named by the allow", OTHER_REGION, REGION, false),
    ];

    for (index, (case, permitted_region, signed_region, served)) in rows.into_iter().enumerate() {
        let document = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": action.clone(),
                "Resource": "*",
                "Condition": { "StringEquals": { "aws:RequestedRegion": permitted_region } },
            }],
        })
        .to_string();
        let role = format!("region-reader-{index}");
        let principal = assumed_role(&router, &role, Some(&document)).await;
        let reply = notifications_in(
            &router,
            &principal.access_key_id,
            signed_region,
            "GET",
            "/notification-hubs",
            None,
        )
        .await;
        if served {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: a call made in the permitted Region is served, got {reply:?}"
            );
        } else {
            assert_refused_in(
                case,
                &reply,
                &principal.arn,
                "ListNotificationHubs",
                None,
                signed_region,
                Refusal::DefaultDeny,
            );
        }
    }
}

/// RULE: the authorization decision is taken BEFORE the service reads its store, so a
/// refused call reports nothing and changes nothing — and an ARN the caller IS permitted to
/// read but the service does not hold is a NOT-FOUND refusal, told apart from the
/// authorization one.
#[tokio::test]
async fn a_refusal_precedes_the_store_and_is_told_apart_from_a_missing_resource() {
    let router = build_router();
    let configuration = given_configuration(&router, "UntouchedConfig").await;
    let account = engine::emulator_account_id();
    let unknown =
        format!("arn:aws:notifications::{account}:configuration/{UNMINTED_CONFIGURATION_ID}");

    // A caller permitted to read EVERY configuration of the account, which is what makes
    // the two refusals below differ in the resource alone.
    let permitted = assumed_role(
        &router,
        "tag-reader-role",
        Some(&allow(
            &json!([
                format!("{ACTION_PREFIX}:ListTagsForResource"),
                format!("{ACTION_PREFIX}:TagResource"),
            ]),
            &json!("*"),
        )),
    )
    .await;
    // And one permitted nothing at all.
    let stranger = assumed_role(&router, "tag-stranger-role", None).await;

    // The permitted caller reaches the store: the ARN it holds answers 200, and the one it
    // does not hold is the tagging plane's own not-found refusal.
    let held = notifications(
        &router,
        &permitted.access_key_id,
        "GET",
        &format!("/tags/{}", label(&configuration)),
        None,
    )
    .await;
    assert_eq!(
        held.status, 200,
        "case \"a permitted read of a held configuration\": it answers 200, got {held:?}"
    );
    let missing = notifications(
        &router,
        &permitted.access_key_id,
        "GET",
        &format!("/tags/{}", label(&unknown)),
        None,
    )
    .await;
    assert_eq!(
        missing.status, 404,
        "case \"a permitted read of an unknown configuration\": it is a 404, got {missing:?}"
    );
    assert_eq!(
        missing.error_code(),
        NOT_FOUND,
        "case \"a permitted read of an unknown configuration\": expected {NOT_FOUND}, got \
         {missing:?}"
    );
    assert_eq!(
        missing.message(),
        NOT_FOUND_MESSAGE,
        "case \"a permitted read of an unknown configuration\": expected the fixed sentence \
         {NOT_FOUND_MESSAGE:?}, got {:?}",
        missing.message()
    );

    // The unpermitted caller is refused for BOTH arns, and learns nothing about which of
    // them the account holds: the refusal differs only in the resource it names.
    for (case, arn) in [
        ("a held configuration", configuration.clone()),
        ("a configuration the account does not hold", unknown.clone()),
    ] {
        let reply = notifications(
            &router,
            &stranger.access_key_id,
            "GET",
            &format!("/tags/{}", label(&arn)),
            None,
        )
        .await;
        assert_refused(
            case,
            &reply,
            &stranger.arn,
            "ListTagsForResource",
            Some(&arn),
            Refusal::DefaultDeny,
        );
    }

    // A refused WRITE left the stored tag set exactly as it was.
    let refused_write = notifications(
        &router,
        &stranger.access_key_id,
        "POST",
        &format!("/tags/{}", label(&configuration)),
        Some(&json!({ "tags": { "team": "intruder" } })),
    )
    .await;
    assert_eq!(
        refused_write.status, ACCESS_DENIED_STATUS,
        "case \"a refused tag write\": it is refused, got {refused_write:?}"
    );
    let tags = notifications(
        &router,
        ACCOUNT_KEY,
        "GET",
        &format!("/tags/{}", label(&configuration)),
        None,
    )
    .await;
    assert_eq!(
        tags.body["tags"],
        json!({}),
        "case \"a refused tag write\": the stored tag set is unchanged, got {tags:?}"
    );
}
