// SPDX-License-Identifier: CC0-1.0

//! A pool that sends through the caller's OWN Amazon SES, over the wire, with both of
//! Amazon SES's surfaces mounted beside this service on ONE shared engine — exactly as
//! the assembled emulator mounts them — so every identity is recorded, verified and
//! authorized through Amazon SES's own wire and judged through the state Amazon SES
//! serves its own reads from.
//!
//! The rule under test: an Amazon SES identity of this account that Amazon SES reports
//! VERIFIED FOR SENDING carries a user pool's email, whatever the pool's `From` address
//! inside it and with no sending-authorization policy on it at all — "the ARN of a
//! verified email address or an address from a verified domain in Amazon SES"
//! (`EmailConfigurationType.SourceArn`,
//! `smithy_query(query="doc",shape="EmailConfigurationType",member="SourceArn")`), and
//! a policy is what an identity the account does not own would need. Only an identity
//! Amazon SES has NOT verified is refused, and its own policy set decides which
//! refusal: the identity-policy class where no document grants Amazon Cognito the send,
//! Amazon SES's own unverified refusal where one does.
//!
//! The rows differ along what the rule generalises over: the CLASS of identity (an
//! apex domain, a subdomain, an address), the Amazon SES SURFACE that recorded it, its
//! verification state, whether it carries a sending-authorization policy, and the
//! `From` address the pool sends as. Every assertion names the case and reports the
//! actual value.
//!
//! Nothing here waits a fixed span for the verification Amazon SES owes the clock: the
//! one wait is a poll loop that looks again until Amazon SES reports the identity
//! verified for sending.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The Region every request below is signed for, and the one each ARN names.
const REGION: &str = "us-east-1";

/// Amazon SES's classic API version, which an `awsQuery` body carries beside its
/// `Action` (`smithy_query(query="service_info")` of that service: 2010-12-01).
const SES_V1_API_VERSION: &str = "2010-12-01";

/// A request's SigV4 credential scope is what routes it to a service. The signature is
/// never checked here: the suite turns request authentication off.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// What a user-pool write naming an identity that grants Amazon Cognito no send is
/// refused with.
const IDENTITY_NOT_ALLOWED: &str = "Cognito is not allowed to use your email identity";

/// How long a poll for the verification Amazon SES owes the clock keeps looking before
/// it gives up. Generous: what is waited for is Amazon SES's own answer, and the rows
/// are about that answer rather than about how fast the host reaches it.
const VERIFIED_BUDGET: Duration = Duration::from_secs(120);

/// How long that poll waits before looking again.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The most pools one `ListUserPools` page serves (`QueryLimitType`'s range maximum,
/// `smithy_query(query="operation",operation="ListUserPools")`).
const MAX_RESULTS: usize = 60;

/// This account's id, as every ARN of this emulator is minted with.
fn account() -> &'static str {
    ::engine::emulator_account_id()
}

/// The ARN of the email identity `identity` names in this account's Amazon SES.
fn identity_arn(identity: &str) -> String {
    format!("arn:aws:ses:{REGION}:{}:identity/{identity}", account())
}

/// One emulator with this service and both Amazon SES surfaces on one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_sesv2_simpleemailservice_v2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_ses_simpleemailservice::EmulatedService::new(engine),
    );
    router.set_request_authentication(false);
    router
}

/// Call a cognito-idp `operation` with `body`, and return its status and JSON body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cognito-idp.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", authorization("cognito-idp"))
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, payload)
}

/// Call a cognito-idp `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// Call Amazon SES's v2 surface at `path`, and return its status and JSON body.
async fn sesv2(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = match &body {
        Some(value) => Bytes::from(value.to_string()),
        None => Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://email.{REGION}.amazonaws.com{path}"))
        .header("host", format!("email.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("ses"))
        .body(payload)
        .expect("the request is well formed");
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

/// Call Amazon SES's classic `awsQuery` surface: `POST /` with the operation in the
/// `Action` form field. Returns the status and the answer as text.
async fn ses_v1(
    router: &MultiServiceRouter,
    action: &str,
    fields: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={SES_V1_API_VERSION}");
    for (name, value) in fields {
        body.push('&');
        body.push_str(name);
        body.push('=');
        // Form-encode the value's reserved characters: an identity carries dots and an
        // address an `@`, which an `application/x-www-form-urlencoded` body escapes.
        for byte in value.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    body.push(char::from(byte));
                }
                other => body.push_str(&format!("%{other:02X}")),
            }
        }
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://email.{REGION}.amazonaws.com/"))
        .header("host", format!("email.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("ses"))
        .body(Bytes::from(body))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    (status, text)
}

/// Which Amazon SES surface records an identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Surface {
    /// The classic `awsQuery` API (`VerifyDomainIdentity`, `VerifyEmailIdentity`).
    Classic,
    /// The v2 REST API (`CreateEmailIdentity`).
    V2,
}

/// Record `identity` with Amazon SES through `surface`, so the account holds it.
async fn record_identity(router: &MultiServiceRouter, case: &str, identity: &str, surface: Surface) {
    match surface {
        Surface::V2 => {
            let (status, payload) = sesv2(
                router,
                "POST",
                "/v2/email/identities",
                Some(json!({ "EmailIdentity": identity })),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: Amazon SES must record {identity:?}, got {status} with {payload}"
            );
        }
        Surface::Classic => {
            let (action, member) = if identity.contains('@') {
                ("VerifyEmailIdentity", "EmailAddress")
            } else {
                ("VerifyDomainIdentity", "Domain")
            };
            let (status, text) = ses_v1(router, action, &[(member, identity)]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: Amazon SES must record {identity:?} through {action}, got \
                 {status} with {text}"
            );
        }
    }
}

/// `CreateEmailIdentityPolicy`: attach `document` to `identity` under `name`.
async fn attach_policy(
    router: &MultiServiceRouter,
    case: &str,
    identity: &str,
    name: &str,
    document: &str,
) {
    let (status, payload) = sesv2(
        router,
        "POST",
        &format!("/v2/email/identities/{identity}/policies/{name}"),
        Some(json!({ "Policy": document })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon SES must attach the policy {name:?} to {identity:?}, got {status} \
         with {payload}"
    );
}

/// A sending-authorization policy that lets Amazon Cognito's email sender send through
/// `identity_arn` for every user pool of this account in this Region.
fn sending_policy(identity_arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AuthorizeCognitoToSend",
            "Effect": "Allow",
            "Principal": { "Service": "email.cognito-idp.amazonaws.com" },
            "Action": "ses:SendEmail",
            "Resource": identity_arn,
            "Condition": {
                "StringEquals": { "aws:SourceAccount": account() },
                "ArnLike": {
                    "aws:SourceArn": format!(
                        "arn:aws:cognito-idp:{REGION}:{}:userpool/*", account()
                    )
                }
            }
        }]
    })
    .to_string()
}

/// Look again until Amazon SES reports `identity` verified for sending — the transition
/// Amazon SES owes the clock — rather than waiting a fixed span for it.
async fn poll_until_verified(router: &MultiServiceRouter, case: &str, identity: &str) {
    let deadline = Instant::now() + VERIFIED_BUDGET;
    loop {
        let (status, payload) = sesv2(
            router,
            "GET",
            &format!("/v2/email/identities/{identity}"),
            None,
        )
        .await;
        if payload["VerifiedForSendingStatus"] == json!(true) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: Amazon SES must report {identity:?} verified for sending, got \
             {status} with {payload}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// What a pool write naming the row's sender must answer: the modelled error code and
/// its message, or `None` where the write is served.
type Refusal = Option<(&'static str, String)>;

/// One row: the Amazon SES identity a pool names as its sender, how that identity came
/// to be what it is, the `From` address the pool sends as, and what the write answers.
struct SenderCase {
    case: &'static str,
    /// The identity as Amazon SES holds it.
    identity: &'static str,
    /// The surface that recorded it.
    surface: Surface,
    /// Whether Amazon SES goes on to verify it for sending.
    verified: bool,
    /// Whether a sending-authorization policy authorizing Amazon Cognito is attached.
    authorized: bool,
    /// The `From` address the pool sends as: an address of the identity for a domain,
    /// the identity itself for an address.
    from: &'static str,
}

impl SenderCase {
    /// The ARN a pool's `EmailConfiguration.SourceArn` names this identity by.
    fn source_arn(&self) -> String {
        identity_arn(self.identity)
    }

    /// What a pool write naming this sender answers.
    fn refusal(&self) -> Refusal {
        match (self.verified, self.authorized) {
            // A verified identity of this account carries the pool's mail, whether or
            // not any policy is attached to it.
            (true, _) => None,
            // Amazon SES has not verified it and its policy set grants Amazon Cognito
            // the send: what is left is Amazon SES's own unverified refusal.
            (false, true) => Some((
                "InvalidParameterException",
                format!(
                    "Cognito received the following error from Amazon SES when attempting to \
                     send email: Email address is not verified. The following identities failed \
                     the check in region {}: {}",
                    REGION.to_uppercase(),
                    self.source_arn()
                ),
            )),
            // Neither verified nor authorized: an identity this service may not use.
            (false, false) => Some((
                "InvalidEmailRoleAccessPolicyException",
                IDENTITY_NOT_ALLOWED.to_string(),
            )),
        }
    }
}

/// The rows, with every identity recorded — and authorized, and waited for — through
/// Amazon SES's own wire first.
async fn senders(router: &MultiServiceRouter) -> Vec<SenderCase> {
    let rows = vec![
        SenderCase {
            case: "a verified apex domain with no sending-authorization policy",
            identity: "pool-mail.example.com",
            surface: Surface::Classic,
            verified: true,
            authorized: false,
            from: "mfa-sender@pool-mail.example.com",
        },
        SenderCase {
            case: "a verified subdomain with no sending-authorization policy",
            identity: "mail.pool.example.net",
            surface: Surface::Classic,
            verified: true,
            authorized: false,
            from: "alerts@mail.pool.example.net",
        },
        SenderCase {
            case: "a verified address identity with no sending-authorization policy",
            identity: "sender@pool.example.org",
            surface: Surface::V2,
            verified: true,
            authorized: false,
            from: "sender@pool.example.org",
        },
        SenderCase {
            case: "a verified address identity that also carries one",
            identity: "authorized-sender@pool.example.org",
            surface: Surface::Classic,
            verified: true,
            authorized: true,
            from: "authorized-sender@pool.example.org",
        },
        SenderCase {
            case: "a domain Amazon SES has not verified, with no policy",
            identity: "unpublished.example.com",
            surface: Surface::V2,
            verified: false,
            authorized: false,
            from: "sender@unpublished.example.com",
        },
        SenderCase {
            case: "a domain Amazon SES has not verified, whose policy authorizes Amazon Cognito",
            identity: "unpublished-authorized.example.com",
            surface: Surface::V2,
            verified: false,
            authorized: true,
            from: "sender@unpublished-authorized.example.com",
        },
    ];
    for row in &rows {
        record_identity(router, row.case, row.identity, row.surface).await;
        if row.authorized {
            attach_policy(
                router,
                row.case,
                row.identity,
                "AuthorizeCognitoToSend",
                &sending_policy(&row.source_arn()),
            )
            .await;
        }
    }
    // Waited for after every identity is recorded, so the rows share one wait rather
    // than one each.
    for row in &rows {
        if row.verified {
            poll_until_verified(router, row.case, row.identity).await;
        }
    }
    rows
}

/// The `EmailConfiguration` a row's pool is written with: the caller's own Amazon SES,
/// the identity as the sender and an address of that identity as the `From`.
fn email_configuration(row: &SenderCase) -> Value {
    json!({
        "EmailSendingAccount": "DEVELOPER",
        "SourceArn": row.source_arn(),
        "From": row.from,
    })
}

/// Assert `payload` is the refusal `expected` names. Every client refusal of this
/// service is served as a 400 whatever status its shape models, so the class a refusal
/// is told apart by is the error code.
fn assert_refusal(case: &str, status: u16, payload: &Value, expected: (&str, String)) {
    let code = payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>");
    let message = payload
        .get("message")
        .or_else(|| payload.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>");
    assert_eq!(
        (status, code, message),
        (400, expected.0, expected.1.as_str()),
        "case {case:?}: expected {expected:?}, got {status} with {payload}"
    );
}

/// The pool `user_pool_id` names, as `DescribeUserPool` renders it.
async fn described(router: &MultiServiceRouter, user_pool_id: &str) -> Value {
    ok(
        router,
        "DescribeUserPool",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await["UserPool"]
        .clone()
}

/// Whether any pool this account holds carries `pool_name`.
async fn pool_is_listed(router: &MultiServiceRouter, pool_name: &str) -> (bool, Value) {
    let listed = ok(router, "ListUserPools", &json!({ "MaxResults": MAX_RESULTS })).await;
    let named = listed["UserPools"]
        .as_array()
        .expect("a listing of pools")
        .iter()
        .any(|entry| entry["Name"] == json!(pool_name));
    (named, listed)
}

#[tokio::test]
async fn create_user_pool_takes_a_verified_sender_with_no_sending_policy() {
    let router = emulator();
    for (index, row) in senders(&router).await.iter().enumerate() {
        let label = row.case;
        let pool_name = format!("developer-sender-create-{index}");
        let (status, payload) = call(
            &router,
            "CreateUserPool",
            &json!({
                "PoolName": pool_name,
                "EmailConfiguration": email_configuration(row),
            }),
        )
        .await;

        match row.refusal() {
            Some(expected) => {
                assert_refusal(label, status, &payload, expected);
                // A refused create leaves no pool behind.
                let (listed, listing) = pool_is_listed(&router, &pool_name).await;
                assert!(
                    !listed,
                    "case {label:?}: a refused create stores no pool, got {listing}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {label:?}: CreateUserPool must serve this sender, got {status} with \
                     {payload}"
                );
                let user_pool_id = payload["UserPool"]["Id"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {label:?}: a minted pool id: {payload}"));
                // Read back through DescribeUserPool: the created pool holds the whole
                // configuration it named.
                let stored = described(&router, user_pool_id).await;
                assert_eq!(
                    stored["EmailConfiguration"],
                    email_configuration(row),
                    "case {label:?}: the created pool must hold the sender it named, got {stored}"
                );
            }
        }
    }
}

#[tokio::test]
async fn update_user_pool_takes_a_verified_sender_with_no_sending_policy() {
    let router = emulator();
    // What every row's pool starts from: the built-in sender, with no identity of this
    // account named at all, so a refused update is visible as the pool still holding
    // exactly this.
    let starting_configuration = json!({ "EmailSendingAccount": "COGNITO_DEFAULT" });

    for (index, row) in senders(&router).await.iter().enumerate() {
        let label = row.case;
        let created = ok(
            &router,
            "CreateUserPool",
            &json!({ "PoolName": format!("developer-sender-update-{index}") }),
        )
        .await;
        let user_pool_id = created["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label:?}: a minted pool id: {created}"))
            .to_string();

        let (status, payload) = call(
            &router,
            "UpdateUserPool",
            &json!({
                "UserPoolId": user_pool_id,
                "EmailConfiguration": email_configuration(row),
            }),
        )
        .await;

        let stored = described(&router, &user_pool_id).await;
        match row.refusal() {
            Some(expected) => {
                assert_refusal(label, status, &payload, expected);
                assert_eq!(
                    stored["EmailConfiguration"], starting_configuration,
                    "case {label:?}: a refused update stores no sender, got {stored}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {label:?}: UpdateUserPool must serve this sender, got {status} with \
                     {payload}"
                );
                assert_eq!(
                    stored["EmailConfiguration"],
                    email_configuration(row),
                    "case {label:?}: the updated pool must hold the sender it named, got {stored}"
                );
            }
        }
    }
}
