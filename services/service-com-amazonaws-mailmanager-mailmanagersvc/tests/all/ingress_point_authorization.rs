// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request create an ingress endpoint — driven end to end over this
//! service's `awsJson1_0` surface, with the IAM store of the SAME shared engine holding the
//! documents in force on the caller.
//!
//! RULE: an ingress-endpoint create is decided at the IAM layer BEFORE the service validates
//! the request or writes anything, as `ses:CreateIngressPoint` on the ingress-endpoint
//! collection of the account and Region the call was signed for, with what the request states
//! about itself in the condition context — the endpoint's type
//! (`ses:MailManagerIngressPointType`) and the ARNs of the rule set
//! (`ses:MailManagerRuleSetArn`) and the traffic policy (`ses:MailManagerTrafficPolicyArn`) it
//! attaches — and, for the tags it applies at creation, as `ses:TagResource` on that same
//! collection with `aws:RequestTag/<key>` and `aws:TagKeys`. A request no document in force
//! allows is refused `AccessDeniedException` with HTTP 403 and IAM's own sentence, and creates
//! nothing; one a document allows goes on to be validated, so a create naming a rule set this
//! account does not hold is answered with the modelled `ValidationException` rather than with a
//! refusal of the caller.
//!
//! The rows span what the rule generalises over: the SHAPE of the grant (none at all, a wildcard
//! action, one scoped to the collection ARN, an explicit deny), the CONDITION KEY it is narrowed
//! by (each of the three a create publishes, on both sides of the value it names), and the
//! separate tagging action (granted, withheld, and narrowed by the tag the request passes).
//!
//! The user, its access key and its inline policy live in the IAM store of the shared engine —
//! the records `iam:CreateUser`, `iam:CreateAccessKey` and `iam:PutUserPolicy` write — so the
//! documents under test are the ones that service holds and the principal is the one the
//! credential belongs to. The fixtures each row acts on are created by the ACCOUNT's own
//! credential, which holds no policies, so they are not what a row is deciding.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_mailmanager_mailmanagersvc::state;
use service_com_amazonaws_mailmanager_mailmanagersvc::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every row signs for; the ARNs a decision is taken on must carry it.
const REGION: &str = "us-west-2";

/// The account id every emulated ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The access key id the ACCOUNT's own published credential presents: neither STS nor IAM holds
/// a record for it, so it speaks for the account, which carries no identity-based policy.
const ACCOUNT_KEY_ID: &str = "AKIDEXAMPLE";

/// The IAM user every row is judged as, the access key id it signs with, and the name of the
/// inline policy it carries.
const USER_NAME: &str = "mail-manager-operator";
const USER_KEY_ID: &str = "AKIAEXAMPLEMAILMANAGER";
const POLICY_NAME: &str = "inline";

/// The action a create performs, and the action the tags it passes perform.
const CREATE_ACTION: &str = "ses:CreateIngressPoint";
const TAGGING_ACTION: &str = "ses:TagResource";

/// One emulator holding this service on one shared engine, whose IAM store the rows seed.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    /// An emulator whose IAM store holds the user [`USER_KEY_ID`] belongs to, carrying
    /// `document` as its one inline policy (`None` for a user carrying no policy at all).
    fn with_policy(document: Option<&Value>) -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here, and the fixed test credentials below are
        // not this process's signing keys; what the rows turn on is WHICH principal the access
        // key id speaks for.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        let harness = Self { router, engine };
        harness.given_user();
        harness.given_user_policy(document);
        harness
    }

    /// Record the user and the key record that maps [`USER_KEY_ID`] to it, as `iam:CreateUser`
    /// and `iam:CreateAccessKey` record them.
    fn given_user(&self) {
        let minted = ::aws_smithy_types::DateTime::from_secs(0);
        let store = iam::service_state(&*self.engine).expect("the IAM store");
        let mut store = store.lock();
        store.users.insert(
            iam::name_key(USER_NAME),
            ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::User {
                path: "/".to_string(),
                user_name: USER_NAME.to_string(),
                user_id: "AIDAEXAMPLEMAILMANAGER".to_string(),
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

    /// Put `document` on that user as its inline policy, as `iam:PutUserPolicy` does; `None`
    /// takes every policy off it, as `iam:DeleteUserPolicy` does.
    fn given_user_policy(&self, document: Option<&Value>) {
        let store = iam::service_state(&*self.engine).expect("the IAM store");
        let mut store = store.lock();
        store.user_inline_policies.remove(&iam::name_key(USER_NAME));
        if let Some(document) = document {
            store.user_inline_policies.insert(
                iam::name_key(USER_NAME),
                BTreeMap::from([(
                    iam::name_key(POLICY_NAME),
                    iam::InlinePolicy {
                        policy_name: POLICY_NAME.to_string(),
                        policy_document: document.to_string(),
                    },
                )]),
            );
        }
    }

    /// Call one operation signed with `access_key_id` — what names the principal the request
    /// speaks for — and return `(http status, parsed body)`.
    async fn call_as(&self, access_key_id: &str, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("MailManagerSvc.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential={access_key_id}/20261021/{REGION}/ses/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid HTTP request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            json!({})
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation as the ACCOUNT's own credential, which carries no policy: how every
    /// fixture a row acts on is created.
    async fn call_as_account(&self, operation: &str, body: Value) -> (u16, Value) {
        self.call_as(ACCOUNT_KEY_ID, operation, body).await
    }

    /// Create a rule set and a traffic policy as the account, and answer their ids.
    async fn attachments(&self, suffix: &str) -> (String, String) {
        let (status, out) = self
            .call_as_account(
                "CreateRuleSet",
                json!({ "RuleSetName": format!("rules-{suffix}"), "Rules": [] }),
            )
            .await;
        assert_eq!(
            status, 200,
            "the fixture rule set must be created, got {status} {out:?}"
        );
        let rule_set_id = out["RuleSetId"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateRuleSet returned no RuleSetId: {out:?}"))
            .to_string();

        let (status, out) = self
            .call_as_account(
                "CreateTrafficPolicy",
                json!({
                    "TrafficPolicyName": format!("policy-{suffix}"),
                    "PolicyStatements": [],
                    "DefaultAction": "ALLOW",
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "the fixture traffic policy must be created, got {status} {out:?}"
        );
        let traffic_policy_id = out["TrafficPolicyId"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateTrafficPolicy returned no TrafficPolicyId: {out:?}"))
            .to_string();

        (rule_set_id, traffic_policy_id)
    }

    /// Every ingress endpoint `ListIngressPoints` reports, as the account.
    async fn listed_ingress_points(&self) -> Vec<Value> {
        let (status, out) = self.call_as_account("ListIngressPoints", json!({})).await;
        assert_eq!(
            status, 200,
            "ListIngressPoints must answer 200, got {status} {out:?}"
        );
        out["IngressPoints"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }
}

/// The IAM user's ARN, as IAM holds it and a refusal names it.
fn user_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:user/{USER_NAME}")
}

/// The collection a create is judged against: every ingress endpoint this account holds in the
/// Region the call was signed for.
fn collection_arn() -> String {
    format!("arn:aws:ses:{REGION}:{ACCOUNT}:mailmanager-ingress-point/*")
}

/// The ARN of the rule set `rule_set_id`, as this service builds it.
fn rule_set_arn(rule_set_id: &str) -> String {
    format!("arn:aws:ses:{REGION}:{ACCOUNT}:mailmanager-rule-set/{rule_set_id}")
}

/// The ARN of the traffic policy `traffic_policy_id`.
fn traffic_policy_arn(traffic_policy_id: &str) -> String {
    format!("arn:aws:ses:{REGION}:{ACCOUNT}:mailmanager-traffic-policy/{traffic_policy_id}")
}

/// The wire error code of a failure body: the `__type` member, without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .split('#')
        .next_back()
        .unwrap_or_default()
        .to_string()
}

/// The `Message` of a failure body.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("<no Message>")
        .to_string()
}

/// A document allowing `actions` on every resource.
fn allow(actions: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": "*" }]
    })
}

/// A document allowing `action` on every resource only under `condition`.
fn allow_under(action: &str, condition: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": action,
            "Resource": "*",
            "Condition": condition,
        }]
    })
}

/// The sentence IAM refuses a request no statement in force allows with.
fn default_deny(action: &str, resource: &str) -> String {
    format!(
        "User: {} is not authorized to perform: {action} on resource: {resource} \
         because no identity-based policy allows the {action} action",
        user_arn()
    )
}

/// The sentence IAM refuses a request an explicit `Deny` covers with.
fn explicit_deny(action: &str, resource: &str) -> String {
    format!(
        "User: {} is not authorized to perform: {action} on resource: {resource} \
         with an explicit deny in an identity-based policy",
        user_arn()
    )
}

/// The body of a create of an `OPEN` endpoint named `name`, attaching `rule_set_id` and
/// `traffic_policy_id`.
fn create_body(name: &str, rule_set_id: &str, traffic_policy_id: &str) -> Value {
    json!({
        "IngressPointName": name,
        "Type": "OPEN",
        "RuleSetId": rule_set_id,
        "TrafficPolicyId": traffic_policy_id,
    })
}

/// Assert that `out` is the 403 `AccessDeniedException` carrying `expected_message`.
fn assert_refused(case: &str, status: u16, out: &Value, expected_message: &str) {
    assert_eq!(
        status, 403,
        "case {case:?}: expected the create to be refused with HTTP 403, got {status} {out:?}"
    );
    assert_eq!(
        error_code(out),
        "AccessDeniedException",
        "case {case:?}: expected the AccessDeniedException code, got {out:?}"
    );
    assert_eq!(
        error_message(out),
        expected_message,
        "case {case:?}: expected IAM's own sentence, got {:?}",
        error_message(out)
    );
}

/// RULE: the create is decided against the documents in force on the principal the request's
/// access key id speaks for — an explicit `Deny` refuses it, an `Allow` about it grants it, and
/// with neither it falls to IAM's default deny — and a refused create stores no endpoint at all.
#[tokio::test]
async fn the_documents_in_force_decide_the_create() {
    // (case, the document in force, the refusal it meets — `None` where the create is allowed)
    let rows: Vec<(&str, Option<Value>, Option<String>)> = vec![
        (
            "no policy at all",
            None,
            Some(default_deny(CREATE_ACTION, &collection_arn())),
        ),
        (
            "an allow of another action of this service, but not this one",
            Some(allow(json!("ses:CreateRuleSet"))),
            Some(default_deny(CREATE_ACTION, &collection_arn())),
        ),
        (
            "an allow of another service's actions",
            Some(allow(json!("s3:*"))),
            Some(default_deny(CREATE_ACTION, &collection_arn())),
        ),
        ("an allow of this action", Some(allow(json!(CREATE_ACTION))), None),
        (
            "an allow of every action of this service",
            Some(allow(json!("ses:*"))),
            None,
        ),
        (
            "an allow scoped to the collection the create reaches",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Action": CREATE_ACTION,
                    "Resource": collection_arn(),
                }],
            })),
            None,
        ),
        (
            "an allow scoped to another account's endpoints",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Action": CREATE_ACTION,
                    "Resource": format!(
                        "arn:aws:ses:{REGION}:210987654321:mailmanager-ingress-point/*"
                    ),
                }],
            })),
            Some(default_deny(CREATE_ACTION, &collection_arn())),
        ),
        (
            "an allow of everything with an explicit deny of this action",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [
                    { "Effect": "Allow", "Action": "*", "Resource": "*" },
                    { "Effect": "Deny", "Action": CREATE_ACTION, "Resource": "*" },
                ],
            })),
            Some(explicit_deny(CREATE_ACTION, &collection_arn())),
        ),
    ];

    for (case, document, refusal) in rows {
        let harness = Harness::with_policy(document.as_ref());
        let (rule_set_id, traffic_policy_id) = harness.attachments("decided").await;
        let (status, out) = harness
            .call_as(
                USER_KEY_ID,
                "CreateIngressPoint",
                create_body("decided-endpoint", &rule_set_id, &traffic_policy_id),
            )
            .await;
        match &refusal {
            Some(expected) => {
                assert_refused(case, status, &out, expected);
                // A refused create performs nothing: the endpoint it would have made is in
                // neither the store nor the listing.
                let listed = harness.listed_ingress_points().await;
                assert!(
                    listed.is_empty(),
                    "case {case:?}: a refused create must store no ingress endpoint, got \
                     {listed:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the create to be allowed, got {status} {out:?}"
                );
                let created = out["IngressPointId"].as_str().unwrap_or_default();
                assert!(
                    !created.is_empty(),
                    "case {case:?}: an allowed create must mint an id, got {out:?}"
                );
            }
        }
    }
}

/// RULE: a grant narrowed by one of the condition keys a create publishes is decided on the
/// value the REQUEST carries for it — the endpoint's type, and the ARNs of the rule set and the
/// traffic policy it attaches — so the request inside the condition is created and the one
/// outside it is refused.
#[tokio::test]
async fn a_grant_narrowed_by_a_published_condition_key_decides_the_create() {
    let harness = Harness::with_policy(None);
    let (granted_rule_set, granted_policy) = harness.attachments("granted").await;
    let (other_rule_set, other_policy) = harness.attachments("other").await;

    // (case, the document, the request inside the grant, the request outside it)
    let rows: Vec<(&str, Value, Value, Value)> = vec![
        (
            "the endpoint type",
            allow_under(
                CREATE_ACTION,
                json!({ "StringEquals": { "ses:MailManagerIngressPointType": "OPEN" } }),
            ),
            create_body("type-inside", &granted_rule_set, &granted_policy),
            json!({
                "IngressPointName": "type-outside",
                "Type": "AUTH",
                "RuleSetId": granted_rule_set,
                "TrafficPolicyId": granted_policy,
                "IngressPointConfiguration": { "SmtpPassword": "Str0ng!Passw0rd-42" },
            }),
        ),
        (
            "the rule set the endpoint attaches, by ARN",
            allow_under(
                CREATE_ACTION,
                json!({
                    "ArnEquals": { "ses:MailManagerRuleSetArn": rule_set_arn(&granted_rule_set) }
                }),
            ),
            create_body("rule-set-inside", &granted_rule_set, &granted_policy),
            create_body("rule-set-outside", &other_rule_set, &granted_policy),
        ),
        (
            "the traffic policy the endpoint attaches, by ARN",
            allow_under(
                CREATE_ACTION,
                json!({
                    "ArnEquals": {
                        "ses:MailManagerTrafficPolicyArn": traffic_policy_arn(&granted_policy)
                    }
                }),
            ),
            create_body("policy-inside", &granted_rule_set, &granted_policy),
            create_body("policy-outside", &granted_rule_set, &other_policy),
        ),
        (
            "the rule set, by an ARN pattern over the ids it admits",
            allow_under(
                CREATE_ACTION,
                json!({
                    "ArnLike": {
                        "ses:MailManagerRuleSetArn": format!(
                            "{}*",
                            rule_set_arn(&granted_rule_set[..8])
                        )
                    }
                }),
            ),
            create_body("pattern-inside", &granted_rule_set, &granted_policy),
            create_body("pattern-outside", &other_rule_set, &granted_policy),
        ),
    ];

    for (case, document, inside, outside) in rows {
        harness.given_user_policy(Some(&document));

        let (status, out) = harness
            .call_as(USER_KEY_ID, "CreateIngressPoint", inside.clone())
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the request inside the condition must be created, got {status} \
             {out:?}"
        );

        let (status, out) = harness
            .call_as(USER_KEY_ID, "CreateIngressPoint", outside.clone())
            .await;
        assert_refused(
            case,
            status,
            &out,
            &default_deny(CREATE_ACTION, &collection_arn()),
        );
    }
}

/// RULE: the tags a create applies at creation time also perform this service's tagging action
/// on the endpoint being created, which AWS keeps separate from the permission to create one: a
/// caller that may create an endpoint but may not tag one is refused — naming the TAGGING action
/// — while the same caller's untagged create is served, and a grant of the tagging action
/// narrowed by `aws:RequestTag/<key>` is decided on the tag the request passes.
#[tokio::test]
async fn tags_applied_at_creation_perform_the_tagging_action() {
    let harness = Harness::with_policy(None);
    let (rule_set_id, traffic_policy_id) = harness.attachments("tagged").await;
    let tagged = |name: &str, value: &str| {
        let mut body = create_body(name, &rule_set_id, &traffic_policy_id);
        body["Tags"] = json!([{ "Key": "team", "Value": value }]);
        body
    };

    // (case, the document, the request, the refusal it meets — `None` where it is created)
    let rows: Vec<(&str, Value, Value, Option<String>)> = vec![
        (
            "an untagged create under a grant of the create alone",
            allow(json!(CREATE_ACTION)),
            create_body("untagged", &rule_set_id, &traffic_policy_id),
            None,
        ),
        (
            "a tagged create under a grant of the create alone",
            allow(json!(CREATE_ACTION)),
            tagged("tagged-without-tagging", "platform"),
            Some(default_deny(TAGGING_ACTION, &collection_arn())),
        ),
        (
            "a tagged create under a grant of both actions",
            allow(json!([CREATE_ACTION, TAGGING_ACTION])),
            tagged("tagged-with-tagging", "platform"),
            None,
        ),
        (
            "a tagged create whose tag satisfies the tagging grant's condition",
            json!({
                "Version": "2012-10-17",
                "Statement": [
                    { "Effect": "Allow", "Action": CREATE_ACTION, "Resource": "*" },
                    {
                        "Effect": "Allow",
                        "Action": TAGGING_ACTION,
                        "Resource": "*",
                        "Condition": {
                            "StringEquals": { "aws:RequestTag/team": "platform" }
                        },
                    },
                ],
            }),
            tagged("tagged-inside-condition", "platform"),
            None,
        ),
        (
            "a tagged create whose tag is outside that condition",
            json!({
                "Version": "2012-10-17",
                "Statement": [
                    { "Effect": "Allow", "Action": CREATE_ACTION, "Resource": "*" },
                    {
                        "Effect": "Allow",
                        "Action": TAGGING_ACTION,
                        "Resource": "*",
                        "Condition": {
                            "StringEquals": { "aws:RequestTag/team": "platform" }
                        },
                    },
                ],
            }),
            tagged("tagged-outside-condition", "finance"),
            Some(default_deny(TAGGING_ACTION, &collection_arn())),
        ),
    ];

    for (case, document, body, refusal) in rows {
        harness.given_user_policy(Some(&document));
        let (status, out) = harness
            .call_as(USER_KEY_ID, "CreateIngressPoint", body.clone())
            .await;
        match &refusal {
            Some(expected) => assert_refused(case, status, &out, expected),
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be allowed, got {status} {out:?}"
            ),
        }
    }
}

/// RULE: authorization is taken BEFORE the request is validated, so a caller the documents do
/// not allow learns nothing about the rule set it named, while an allowed create naming a rule
/// set this account does not hold is answered with the modelled `ValidationException` and the
/// sentence an attaching call states an absent rule set in.
#[tokio::test]
async fn authorization_is_decided_before_the_attachment_is_resolved() {
    let harness = Harness::with_policy(None);
    let (_rule_set_id, traffic_policy_id) = harness.attachments("ordering").await;

    // Rule set ids this account holds no rule set under: one nothing minted, and one shaped like
    // an id of this service.
    for absent in ["no-such-rule-set", "rs-0123456789abcdef01234567"] {
        // Refused on the authorization, with nothing said about the rule set.
        harness.given_user_policy(None);
        let (status, out) = harness
            .call_as(
                USER_KEY_ID,
                "CreateIngressPoint",
                create_body("ordering-endpoint", absent, &traffic_policy_id),
            )
            .await;
        assert_refused(
            absent,
            status,
            &out,
            &default_deny(CREATE_ACTION, &collection_arn()),
        );

        // Allowed, so the create goes on to resolve the attachment and states that refusal
        // instead.
        harness.given_user_policy(Some(&allow(json!("ses:*"))));
        let (status, out) = harness
            .call_as(
                USER_KEY_ID,
                "CreateIngressPoint",
                create_body("ordering-endpoint", absent, &traffic_policy_id),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {absent:?}: an allowed create naming an absent rule set must be refused with \
             HTTP 400, got {status} {out:?}"
        );
        assert_eq!(
            error_code(&out),
            "ValidationException",
            "case {absent:?}: expected the ValidationException code, got {out:?}"
        );
        assert_eq!(
            error_message(&out),
            state::ATTACHED_RULE_SET_NOT_FOUND_MESSAGE,
            "case {absent:?}: expected the sentence an attaching call states an absent rule set \
             in, got {:?}",
            error_message(&out)
        );
    }

    let listed = harness.listed_ingress_points().await;
    assert!(
        listed.is_empty(),
        "no endpoint may be stored for a create that was refused either way, got {listed:?}"
    );
}
