// SPDX-License-Identifier: CC0-1.0

//! The per-request CONFIGURATION OVERRIDES a send states, over this surface's two sends, end to
//! end over HTTP.
//!
//! Two rules these rows pin.
//!
//! **Who may apply them.** `ConfigurationOverrides$Tracking` "overrides the open and click
//! tracking settings that would otherwise apply to the message", which is a second thing the
//! caller asks for in the one call: it is performed under the IAM action
//! `ses:ApplyTrackingConfigurationOverrides`, decided with the settings the request states as the
//! condition keys `ses:OpenTrackingEnabled` and `ses:ClickTrackingEnabled`. So a policy may
//! permit the send and withhold the override, and may scope the override to the settings it
//! names: a caller whose documents deny that action for what this send states is refused HTTP 403
//! `AccessDeniedException`, with the sentence naming the principal and that action — and the send
//! performs nothing, so nothing is logged for it.
//!
//! **What they change.** An override "applies only to the message or messages in the request that
//! contains it. It doesn't change your account-level settings, and it doesn't change the
//! configuration set that the request uses": the messages of THAT request are accepted under the
//! tracking it states, and a later read of the configuration set reports the engagement setting
//! it already held.
//!
//! The rows span what the rules generalise over: which send states the override, which of the two
//! settings it states and with which value, a send that states none at all, and what the caller's
//! policy says — a grant of the send alone, a grant of both actions, a grant denying the override
//! for one setting's value, and the account's own credential, which holds no policies.
//!
//! The principals are made with IAM's and STS's OWN operations over the same engine, so the
//! documents this service decides on are the ones those services wrote and the principal a
//! refusal blames is the identity STS reports for the credential that signed.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::state::{
    ComAmazonawsSesv2SimpleemailserviceV2State, EngagementTracking, FEATURE_DISABLED,
    FEATURE_ENABLED,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::configuration_set_cursor_shared_across_surfaces::element;
use crate::json_wire::query_component;

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The access-key id standing for the account's own published credential, which holds no IAM
/// policies.
const ACCOUNT_KEY: &str = "EMULATORTESTKEY12345";

/// The verified sending domain and the address inside it every send is from.
const SENDER_DOMAIN: &str = "overrides.example.com";
const SENDER: &str = "sender@overrides.example.com";

/// The mailbox every send is addressed to.
const RECIPIENT: &str = "rcpt@elsewhere.example.org";

/// The stored template a bulk send renders from.
const TEMPLATE: &str = "overrides";

/// The configuration set the sends are made with, whose own engagement setting the rows read
/// back.
const SET: &str = "overrides-set";

/// The IAM action applying a send's tracking overrides is performed under.
const APPLY_ACTION: &str = "ses:ApplyTrackingConfigurationOverrides";

/// The condition key naming what a send states for click tracking.
const CLICK_KEY: &str = "ses:ClickTrackingEnabled";

/// One answered request.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    fn message(&self) -> String {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// A principal a send is signed as: the key it presents and the ARN a refusal blames it by.
#[derive(Debug)]
struct Principal {
    access_key_id: String,
    arn: String,
}

/// A SigV4 `Authorization` header whose credential scope names `service`; the signature is never
/// checked here, and the access key id is what resolves the caller.
fn authorization(access_key_id: &str, service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0"
    )
}

/// This surface beside the IAM and STS services the principals are made with, on ONE engine.
struct Ses {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Ses {
    fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_sesv2_simpleemailservice_v2::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        crate::send_sandbox_destination_gate::given_production_access(&engine);
        Self { engine, router }
    }

    /// One call of this surface's own REST API, signed with `access_key_id`.
    async fn call(
        &self,
        access_key_id: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Reply {
        let payload = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize body")),
            None => Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://email.{REGION}.amazonaws.com{path}"))
            .header("host", format!("email.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header("authorization", authorization(access_key_id, "ses"))
            .body(payload)
            .expect("build request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(|raw| raw.split('#').next_back().unwrap_or(raw).to_string());
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// One awsQuery setup call to IAM or STS, signed with the account's own credential.
    async fn query(
        &self,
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
            body.push_str(&query_component(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{signing_name}.amazonaws.com"))
            .header("content-type", "application/x-www-form-urlencoded")
            .header("authorization", authorization(ACCOUNT_KEY, signing_name))
            .body(Bytes::from(body))
            .expect("build request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        assert_eq!(
            status, 200,
            "case {action:?}: the setup call must succeed, got {status} with {text}"
        );
        text
    }

    /// An assumed-role session whose role carries `policy` as its inline policy.
    async fn assumed_role(&self, role_name: &str, policy: &str) -> Principal {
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
        self.query(
            "iam",
            "2010-05-08",
            "CreateRole",
            &[
                ("RoleName", role_name.to_string()),
                ("AssumeRolePolicyDocument", trust),
            ],
        )
        .await;
        self.query(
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
        let assumed = self
            .query(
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
        let read = |name: &str| {
            element(&assumed, name).unwrap_or_else(|| panic!("no <{name}> element in {assumed}"))
        };
        Principal {
            access_key_id: read("AccessKeyId"),
            arn: read("Arn"),
        }
    }

    /// The account with the sending domain verified, the template stored and the configuration
    /// set created — with `engagement_metrics` as the set's own engagement setting when stated.
    async fn seed(&self, engagement_metrics: Option<&str>) {
        for (path, body) in [
            (
                "/v2/email/identities",
                json!({"EmailIdentity": SENDER_DOMAIN}),
            ),
            (
                "/v2/email/templates",
                json!({
                    "TemplateName": TEMPLATE,
                    "TemplateContent": {"Subject": "Your receipt", "Text": "Thanks."},
                }),
            ),
            (
                "/v2/email/configuration-sets",
                match engagement_metrics {
                    None => json!({"ConfigurationSetName": SET}),
                    Some(status) => json!({
                        "ConfigurationSetName": SET,
                        "VdmOptions": {"DashboardOptions": {"EngagementMetrics": status}},
                    }),
                },
            ),
        ] {
            let created = self.call(ACCOUNT_KEY, "POST", path, Some(body)).await;
            assert_eq!(
                created.status, 200,
                "the setup call {path} must succeed, got {} {:?}",
                created.status, created.body
            );
        }
        // The verification the clock owes the domain identity, brought into the past: this suite
        // serves no DNS, so it stands in for the Easy DKIM publication the way every other suite
        // of this crate does.
        let state = self
            .engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
        let past = SystemTime::now()
            .checked_sub(Duration::from_secs(1))
            .expect("an instant before now");
        let mut store = state.lock();
        for record in store.identities.values_mut() {
            record.verification_due_at = past;
        }
        store.settle(SystemTime::now());
    }

    /// The outbound log, newest entries last.
    fn logged(&self) -> Vec<(String, EngagementTracking)> {
        let state = self
            .engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
        let store = state.lock();
        store
            .sent_messages
            .iter()
            .map(|message| (message.message_id.clone(), message.engagement_tracking))
            .collect()
    }
}

/// The `ConfigurationOverrides` stating `open` and `click`.
fn overrides(open: Option<&str>, click: Option<&str>) -> Value {
    let mut tracking = json!({});
    if let Some(open) = open {
        tracking["OpenTrackingEnabled"] = json!(open);
    }
    if let Some(click) = click {
        tracking["ClickTrackingEnabled"] = json!(click);
    }
    json!({"Tracking": tracking})
}

/// A policy document carrying `statements`.
fn policy(statements: Value) -> String {
    json!({"Version": "2012-10-17", "Statement": statements}).to_string()
}

/// How this service refuses a caller that may not apply the overrides its send states.
fn not_authorized(principal: &str) -> String {
    format!("User '{principal}' is not authorized to perform '{APPLY_ACTION}'")
}

/// The request one send or the other makes, with `configuration_overrides` as stated.
fn send_request(bulk: bool, configuration_overrides: Option<Value>) -> (&'static str, Value) {
    let mut body = if bulk {
        json!({
            "FromEmailAddress": SENDER,
            "ConfigurationSetName": SET,
            "DefaultContent": {"Template": {"TemplateName": TEMPLATE, "TemplateData": "{}"}},
            "BulkEmailEntries": [{"Destination": {"ToAddresses": [RECIPIENT]}}],
        })
    } else {
        json!({
            "FromEmailAddress": SENDER,
            "ConfigurationSetName": SET,
            "Destination": {"ToAddresses": [RECIPIENT]},
            "Content": {"Simple": {
                "Subject": {"Data": "Your receipt"},
                "Body": {"Text": {"Data": "Thanks."}},
            }},
        })
    };
    if let Some(stated) = configuration_overrides {
        body["ConfigurationOverrides"] = stated;
    }
    let path = if bulk {
        "/v2/email/outbound-bulk-emails"
    } else {
        "/v2/email/outbound-emails"
    };
    (path, body)
}

/// RULE: applying a send's tracking overrides is performed under
/// `ses:ApplyTrackingConfigurationOverrides` and decided with the settings the request states as
/// its condition keys — so a policy that denies that action for one setting's value refuses
/// exactly the sends that state it, and permits the sends that state anything else or nothing at
/// all.
#[tokio::test]
async fn a_policy_decides_which_tracking_overrides_a_send_may_apply() {
    let ses = Ses::new();
    ses.seed(None).await;
    // The policy the recorded account carries: the send and the override are both granted, and
    // the override is denied for one value of one setting.
    let sender = ses
        .assumed_role(
            "sesv2-overrides-sender",
            &policy(json!([
                {"Effect": "Allow", "Action": ["ses:SendEmail", "ses:SendBulkEmail"], "Resource": "*"},
                {"Effect": "Allow", "Action": APPLY_ACTION, "Resource": "*"},
                {
                    "Effect": "Deny",
                    "Action": APPLY_ACTION,
                    "Resource": "*",
                    "Condition": {"StringEquals": {CLICK_KEY: FEATURE_ENABLED}},
                },
            ])),
        )
        .await;
    // (case, the overrides the send states, whether the policy refuses it)
    let rows: [(&str, Option<Value>, bool); 6] = [
        (
            "click tracking enabled, which the policy denies",
            Some(overrides(None, Some(FEATURE_ENABLED))),
            true,
        ),
        (
            "both settings enabled, the denied value among them",
            Some(overrides(Some(FEATURE_ENABLED), Some(FEATURE_ENABLED))),
            true,
        ),
        (
            "click tracking disabled, which the policy permits",
            Some(overrides(None, Some(FEATURE_DISABLED))),
            false,
        ),
        (
            "open tracking alone, which the denied clause states nothing about",
            Some(overrides(Some(FEATURE_ENABLED), None)),
            false,
        ),
        (
            "both settings disabled",
            Some(overrides(Some(FEATURE_DISABLED), Some(FEATURE_DISABLED))),
            false,
        ),
        ("no overrides at all", None, false),
    ];
    for bulk in [false, true] {
        for (row, stated, refused) in &rows {
            let case = format!("{row}, as {}", if bulk { "a bulk send" } else { "a send" });
            let before = ses.logged().len();
            let (path, body) = send_request(bulk, stated.clone());
            let reply = ses
                .call(&sender.access_key_id, "POST", path, Some(body))
                .await;
            if *refused {
                assert_eq!(
                    (reply.status, reply.error_code.as_deref()),
                    (403, Some("AccessDeniedException")),
                    "case {case:?}: expected the override to be refused, got {} {:?}",
                    reply.status,
                    reply.body
                );
                assert_eq!(
                    reply.message(),
                    not_authorized(&sender.arn),
                    "case {case:?}: expected the service's own sentence, got {:?}",
                    reply.message()
                );
                assert_eq!(
                    ses.logged().len(),
                    before,
                    "case {case:?}: a refused send logs no message"
                );
                continue;
            }
            assert_eq!(
                reply.status,
                200,
                "case {case:?}: expected the send to be served, got {} {:?} ({})",
                reply.status,
                reply.body,
                reply.message()
            );
            assert_eq!(
                ses.logged().len(),
                before + 1,
                "case {case:?}: expected the send to log its one message"
            );
        }
    }
}

/// RULE: the override is a permission of its own, so a caller granted the SEND alone may not
/// apply one — while one granted both, and the account's own credential, may.
#[tokio::test]
async fn applying_an_override_needs_its_own_grant() {
    let ses = Ses::new();
    ses.seed(None).await;
    let send_only = ses
        .assumed_role(
            "sesv2-overrides-send-only",
            &policy(json!([{
                "Effect": "Allow",
                "Action": ["ses:SendEmail", "ses:SendBulkEmail"],
                "Resource": "*",
            }])),
        )
        .await;
    let both = ses
        .assumed_role(
            "sesv2-overrides-both",
            &policy(json!([{"Effect": "Allow", "Action": "ses:*", "Resource": "*"}])),
        )
        .await;

    let stated = Some(overrides(Some(FEATURE_ENABLED), Some(FEATURE_ENABLED)));
    for bulk in [false, true] {
        let kind = if bulk { "a bulk send" } else { "a send" };
        // The caller granted the send alone: the send it makes WITHOUT an override is served,
        // and the same send with one is not.
        let (path, body) = send_request(bulk, None);
        let plain = ses
            .call(&send_only.access_key_id, "POST", path, Some(body))
            .await;
        assert_eq!(
            plain.status,
            200,
            "case \"{kind} with no override, granted the send alone\": expected it to be served, \
             got {} {:?} ({})",
            plain.status,
            plain.body,
            plain.message()
        );
        let (path, body) = send_request(bulk, stated.clone());
        let refused = ses
            .call(&send_only.access_key_id, "POST", path, Some(body))
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (403, Some("AccessDeniedException")),
            "case \"{kind} with an override, granted the send alone\": expected the override to \
             be refused, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.message(),
            not_authorized(&send_only.arn),
            "case \"{kind} with an override, granted the send alone\": expected the service's own \
             sentence, got {:?}",
            refused.message()
        );

        // A caller granted every action of this service, and the account's own credential, which
        // holds no policies at all.
        for (who, key) in [
            ("a role granting every action", both.access_key_id.as_str()),
            ("the account's own credential", ACCOUNT_KEY),
        ] {
            let (path, body) = send_request(bulk, stated.clone());
            let allowed = ses.call(key, "POST", path, Some(body)).await;
            assert_eq!(
                allowed.status,
                200,
                "case \"{kind} with an override, as {who}\": expected it to be served, got {} \
                 {:?} ({})",
                allowed.status,
                allowed.body,
                allowed.message()
            );
        }
    }
}

/// RULE: an override applies to the messages of its own request and to nothing else — those
/// messages are accepted under the tracking it states, the configuration set's own engagement
/// setting is left exactly as it was, and the next send with no override is accepted under that
/// setting again.
#[tokio::test]
async fn an_override_applies_to_its_own_request_and_changes_no_setting() {
    let ses = Ses::new();
    // The set states its own engagement setting, which is what applies to a send that overrides
    // nothing.
    ses.seed(Some(FEATURE_ENABLED)).await;

    let read_set = || async {
        ses.call(
            ACCOUNT_KEY,
            "GET",
            &format!("/v2/email/configuration-sets/{SET}"),
            None,
        )
        .await
    };
    let before = read_set().await;
    assert_eq!(
        before
            .body
            .pointer("/VdmOptions/DashboardOptions/EngagementMetrics")
            .and_then(Value::as_str),
        Some(FEATURE_ENABLED),
        "the set must hold its own engagement setting first, got {:?}",
        before.body
    );

    // (case, the overrides stated, the tracking the messages of that request are accepted under)
    let rows: [(&str, Option<Value>, EngagementTracking); 4] = [
        (
            "no override, so the set's own setting applies",
            None,
            EngagementTracking {
                open: true,
                click: true,
            },
        ),
        (
            "both settings turned off for this request only",
            Some(overrides(Some(FEATURE_DISABLED), Some(FEATURE_DISABLED))),
            EngagementTracking {
                open: false,
                click: false,
            },
        ),
        (
            "clicks turned off for this request only",
            Some(overrides(None, Some(FEATURE_DISABLED))),
            EngagementTracking {
                open: true,
                click: false,
            },
        ),
        (
            "opens turned off for this request only",
            Some(overrides(Some(FEATURE_DISABLED), None)),
            EngagementTracking {
                open: false,
                click: true,
            },
        ),
    ];
    for bulk in [false, true] {
        for (row, stated, expected) in &rows {
            let case = format!("{row}, as {}", if bulk { "a bulk send" } else { "a send" });
            let before = ses.logged().len();
            let (path, body) = send_request(bulk, stated.clone());
            let reply = ses.call(ACCOUNT_KEY, "POST", path, Some(body)).await;
            assert_eq!(
                reply.status,
                200,
                "case {case:?}: expected the send to be served, got {} {:?} ({})",
                reply.status,
                reply.body,
                reply.message()
            );
            let logged = ses.logged();
            assert_eq!(
                logged.len(),
                before + 1,
                "case {case:?}: expected the send to log its one message"
            );
            let (message_id, tracking) = logged.last().cloned().expect("the message just logged");
            assert_eq!(
                tracking, *expected,
                "case {case:?}: expected message {message_id} to be accepted under {expected:?}, \
                 got {tracking:?}"
            );
            // And the set itself is untouched by the override the request stated.
            let after = read_set().await;
            assert_eq!(
                after
                    .body
                    .pointer("/VdmOptions/DashboardOptions/EngagementMetrics")
                    .and_then(Value::as_str),
                Some(FEATURE_ENABLED),
                "case {case:?}: expected the set's own engagement setting to be unchanged, got \
                 {:?}",
                after.body
            );
        }
    }
}
