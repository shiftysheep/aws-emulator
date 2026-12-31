// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for, driven end
//! to end over the real wire path.
//!
//! The RULE under test: **an operation of AWS Auto Scaling (scaling plans) is authorized
//! as `autoscaling-plans:<OperationName>` taken on NO resource of its own — the service
//! declares no resource shape, no ARN member and no condition key of its own — so an
//! identity-based statement is about the call only when its `Action` element covers that
//! action, its `Resource` element covers everything, and its `Condition` holds for the
//! global keys the request actually carries; with no such statement the call falls to IAM's
//! default deny and is refused HTTP 400 `AccessDeniedException` with IAM's sentence, and
//! performs nothing.**
//!
//! Every call goes through [`MultiServiceRouter::dispatch`], with the IAM and STS services
//! mounted on the same engine — the assembly `core/router`'s `build_router` performs,
//! narrowed to what this rule touches — so the policies the decision is taken against are
//! the ones IAM's own operations wrote.
//!
//! The rows differ along what the rule generalises over: whether a statement exists at all,
//! which actions its `Action` element names, what its `Resource` element covers (everything,
//! a scaling-plan ARN pattern, one such ARN, another service's resources), which condition
//! key its `Condition` tests (the Region, a key this service prefixes itself, a resource
//! tag, the ABSENCE of a resource tag) and whether a `Deny` stands beside the grant — and
//! the per-operation test drives the same rule through all six operations of the service.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscalingplans_anyscalescalingplannerfrontendservice::EmulatedService;

use crate::scaling_plan_lifecycle::{error_code, error_message};

/// The Region every request here is made in, which is the value `aws:RequestedRegion`
/// answers with.
const REGION: &str = "us-east-1";

/// Another Region, for the row whose grant is conditioned on one the request did not name.
const OTHER_REGION: &str = "eu-west-1";

/// The `X-Amz-Target` prefix of this service, from the crate's OPERATIONS.md.
const TARGET_PREFIX: &str = "AnyScaleScalingPlannerFrontendService";

/// The wire error code of an authorization refusal, spelled here rather than imported so a
/// wrong constant in the implementation cannot make this suite pass.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// The status such a refusal travels with.
const ACCESS_DENIED_STATUS: u16 = 400;

/// This service's IAM action prefix.
const ACTION_PREFIX: &str = "autoscaling-plans";

/// An access-key id neither STS nor IAM holds a record for: the account's own published
/// credential, which holds no IAM policies and is allowed, exactly as AWS account root
/// credentials are.
const ACCOUNT_KEY: &str = "AKIDEMULATOR";

/// The name every inline policy this suite writes is stored under.
const INLINE_POLICY_NAME: &str = "asp-probe";

/// The token a row writes where its own caller's user name goes, substituted once the row
/// knows which user it is driving.
const USER_PLACEHOLDER: &str = "<the caller>";

/// A global condition key no request to this service carries a value for: it is set only
/// for a temporary credential ("aws:TokenIssueTime — ... present only in requests that are
/// signed using temporary credentials", IAM global condition context keys), and these rows
/// sign with an IAM user's long-term key.
const ABSENT_GLOBAL_KEY: &str = "aws:TokenIssueTime";

/// Every operation this service declares (`smithy_query(query="digest")`).
const OPERATIONS: [&str; 6] = [
    "CreateScalingPlan",
    "DeleteScalingPlan",
    "DescribeScalingPlanResources",
    "DescribeScalingPlans",
    "GetScalingPlanResourceForecastData",
    "UpdateScalingPlan",
];

/// The emulator these tests drive: one shared engine carrying this service beside the IAM
/// and STS services the principals and their policies are made with.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests sign nothing: the `Authorization` header carries only the credential
        // scope, which is where a service reads the caller's access key id from.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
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
        Self { router }
    }

    /// One call to this service, with `access_key_id` in the SigV4 credential scope.
    async fn call(&self, access_key_id: &str, operation: &str, body: &Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri(format!("https://{ACTION_PREFIX}.{REGION}.amazonaws.com/"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/\
                     {ACTION_PREFIX}/aws4_request, SignedHeaders=host;x-amz-target, \
                     Signature=0000"
                ),
            )
            .body(::bytes::Bytes::from(body.to_string()))
            .expect("the request builds");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, payload)
    }

    /// One IAM awsQuery call, made as the account's own credential, that must succeed.
    async fn iam(&self, action: &str, params: &[(&str, String)]) -> String {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (name, value) in params {
            body.push('&');
            body.push_str(name);
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = ::http::Request::builder()
            .method("POST")
            .uri("https://iam.amazonaws.com/")
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/{REGION}/iam/\
                     aws4_request, SignedHeaders=host, Signature=0000"
                ),
            )
            .body(::bytes::Bytes::from(body))
            .expect("the awsQuery request builds");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        assert_eq!(
            status, 200,
            "case {action} {params:?}: the setup call must succeed, got {status} {text}"
        );
        text
    }

    /// Create an IAM user carrying `policy` as its inline policy (when one is given), and
    /// answer its long-term access key id.
    async fn user_key(&self, user_name: &str, policy: Option<&str>) -> String {
        self.iam("CreateUser", &[("UserName", user_name.to_string())])
            .await;
        if let Some(policy) = policy {
            self.put_user_policy(user_name, policy).await;
        }
        let minted = self
            .iam("CreateAccessKey", &[("UserName", user_name.to_string())])
            .await;
        xml_element(&minted, "AccessKeyId")
            .unwrap_or_else(|| panic!("CreateAccessKey must answer an AccessKeyId, got {minted}"))
    }

    /// Put (or replace) the inline policy of `user_name`.
    async fn put_user_policy(&self, user_name: &str, policy: &str) {
        self.iam(
            "PutUserPolicy",
            &[
                ("UserName", user_name.to_string()),
                ("PolicyName", INLINE_POLICY_NAME.to_string()),
                ("PolicyDocument", policy.to_string()),
            ],
        )
        .await;
    }
}

/// Percent-encode one awsQuery form value.
fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// The text of the first `<name>` element of an awsQuery answer.
fn xml_element(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}

/// The ARN of an IAM user of this account, as IAM reports it.
fn user_arn(user_name: &str) -> String {
    format!(
        "arn:aws:iam::{}:user/{user_name}",
        engine::emulator_account_id()
    )
}

/// The IAM action one operation of this service is authorized under.
fn action_of(operation: &str) -> String {
    format!("{ACTION_PREFIX}:{operation}")
}

/// A request body that satisfies each operation's `@required` members, so a refused call is
/// refused by the GATE rather than by the constraint walk in front of it.
fn body_of(operation: &str) -> Value {
    match operation {
        "CreateScalingPlan" => json!({
            "ScalingPlanName": "probe-plan",
            "ApplicationSource": {"TagFilters": [{"Key": "env", "Values": ["probe"]}]},
            "ScalingInstructions": [instruction()],
        }),
        "UpdateScalingPlan" => json!({
            "ScalingPlanName": "probe-plan",
            "ScalingPlanVersion": 1,
            "ScalingInstructions": [instruction()],
        }),
        "DeleteScalingPlan" | "DescribeScalingPlanResources" => json!({
            "ScalingPlanName": "probe-plan",
            "ScalingPlanVersion": 1,
        }),
        "GetScalingPlanResourceForecastData" => json!({
            "ScalingPlanName": "probe-plan",
            "ScalingPlanVersion": 1,
            "ServiceNamespace": "dynamodb",
            "ResourceId": "table/probe",
            "ScalableDimension": "dynamodb:table:ReadCapacityUnits",
            "ForecastDataType": "CapacityForecast",
            "StartTime": 1_767_225_600,
            "EndTime": 1_767_229_200,
        }),
        _ => json!({}),
    }
}

/// One scaling instruction, for the two operations that carry a list of them.
fn instruction() -> Value {
    json!({
        "ServiceNamespace": "dynamodb",
        "ResourceId": "table/probe",
        "ScalableDimension": "dynamodb:table:ReadCapacityUnits",
        "MinCapacity": 1,
        "MaxCapacity": 10,
        "TargetTrackingConfigurations": [{
            "PredefinedScalingMetricSpecification": {
                "PredefinedScalingMetricType": "DynamoDBReadCapacityUtilization"
            },
            "TargetValue": 50.0
        }],
    })
}

/// What a row expects of the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// IAM permits the call, so the gate does not refuse it.
    Served,
    /// No readable statement allows the action: IAM's default deny.
    NothingAllows,
    /// A statement of the principal's own documents explicitly denies it.
    ExplicitDeny,
}

impl Expect {
    /// The sentence a refusal of `action` by `principal` states, as AWS words it: the fixed
    /// text spelled out here rather than imported, with the principal and the action as its
    /// only variable parts.
    fn message(self, principal: &str, action: &str) -> Option<String> {
        let reason = match self {
            Self::Served => return None,
            Self::NothingAllows => {
                format!("because no identity-based policy allows the {action} action")
            }
            Self::ExplicitDeny => {
                "with an explicit deny in an identity-based policy".to_string()
            }
        };
        Some(format!(
            "User: {principal} is not authorized to perform: {action} {reason}"
        ))
    }
}

/// Assert one answer against what the row expects of it.
fn check(case: &str, principal: &str, action: &str, expect: Expect, status: u16, payload: &Value) {
    match expect.message(principal, action) {
        None => assert_ne!(
            error_code(payload),
            ACCESS_DENIED_CODE,
            "case {case:?}: expected {action} to be served, got {status} with {payload}"
        ),
        Some(message) => {
            assert_eq!(
                (status, error_code(payload)),
                (ACCESS_DENIED_STATUS, ACCESS_DENIED_CODE),
                "case {case:?}: expected {ACCESS_DENIED_STATUS} {ACCESS_DENIED_CODE} for \
                 {action}, got {status} with {payload}"
            );
            let actual = error_message(payload);
            assert_eq!(
                actual, message,
                "case {case:?}: expected IAM's sentence {message:?}, got {actual:?}"
            );
        }
    }
}

/// An identity-based document with one statement, as JSON text.
fn statement(effect: &str, action: &str, resource: &str, condition: Option<Value>) -> Value {
    let mut entry = json!({"Effect": effect, "Action": action, "Resource": resource});
    if let Some(condition) = condition {
        entry["Condition"] = condition;
    }
    entry
}

/// A policy document carrying `statements`.
fn document(statements: Vec<Value>) -> String {
    json!({"Version": "2012-10-17", "Statement": statements}).to_string()
}

/// A one-entry condition map, for a key spelled at run time.
fn one_key(key: &str, value: &str) -> Value {
    let mut entries = serde_json::Map::new();
    entries.insert(key.to_string(), json!(value));
    Value::Object(entries)
}

/// RULE: a statement grants a call of this service only when it names the action, covers
/// every resource and its condition holds for the keys the request carries.
#[tokio::test]
async fn a_grant_covers_a_call_only_when_its_resource_and_condition_do() {
    let describe = action_of("DescribeScalingPlans");
    // (case, the policy in force on the caller, what the answer must be)
    let rows: Vec<(&str, Option<String>, Expect)> = vec![
        ("no statement at all", None, Expect::NothingAllows),
        (
            "the action on every resource",
            Some(document(vec![statement("Allow", &describe, "*", None)])),
            Expect::Served,
        ),
        (
            "a wildcard over this service's actions",
            Some(document(vec![statement(
                "Allow",
                &format!("{ACTION_PREFIX}:*"),
                "*",
                None,
            )])),
            Expect::Served,
        ),
        (
            "the action scoped to a scaling-plan ARN pattern",
            Some(document(vec![statement(
                "Allow",
                &describe,
                &format!(
                    "arn:aws:{ACTION_PREFIX}:{REGION}:{}:scalingplan/*",
                    engine::emulator_account_id()
                ),
                None,
            )])),
            Expect::NothingAllows,
        ),
        (
            "the action scoped to one scaling-plan ARN",
            Some(document(vec![statement(
                "Allow",
                &describe,
                &format!(
                    "arn:aws:{ACTION_PREFIX}:{REGION}:{}:scalingplan/probe-plan",
                    engine::emulator_account_id()
                ),
                None,
            )])),
            Expect::NothingAllows,
        ),
        (
            "the action scoped to another service's resources",
            Some(document(vec![statement(
                "Allow",
                &describe,
                &format!(
                    "arn:aws:autoscaling:{REGION}:{}:autoScalingGroup:*",
                    engine::emulator_account_id()
                ),
                None,
            )])),
            Expect::NothingAllows,
        ),
        (
            "only another action of this service",
            Some(document(vec![statement(
                "Allow",
                &action_of("DescribeScalingPlanResources"),
                "*",
                None,
            )])),
            Expect::NothingAllows,
        ),
        (
            "conditioned on the Region the request was made in",
            Some(document(vec![statement(
                "Allow",
                &describe,
                "*",
                Some(json!({"StringEquals": {"aws:RequestedRegion": REGION}})),
            )])),
            Expect::Served,
        ),
        (
            "conditioned on another Region",
            Some(document(vec![statement(
                "Allow",
                &describe,
                "*",
                Some(json!({"StringEquals": {"aws:RequestedRegion": OTHER_REGION}})),
            )])),
            Expect::NothingAllows,
        ),
        (
            "conditioned on a condition key this service prefixes itself",
            Some(document(vec![statement(
                "Allow",
                &describe,
                "*",
                Some(json!({
                    "StringEquals": one_key(
                        &format!("{ACTION_PREFIX}:scaling-plan-name"),
                        "probe-plan",
                    )
                })),
            )])),
            Expect::NothingAllows,
        ),
        (
            "conditioned on the absence of a resource tag",
            Some(document(vec![statement(
                "Allow",
                &describe,
                "*",
                Some(json!({"Null": {"aws:ResourceTag/env": "true"}})),
            )])),
            Expect::Served,
        ),
        (
            "conditioned on the value of a resource tag",
            Some(document(vec![statement(
                "Allow",
                &describe,
                "*",
                Some(json!({"StringEquals": {"aws:ResourceTag/env": "probe"}})),
            )])),
            Expect::NothingAllows,
        ),
        (
            "conditioned on the absence of a key no request here carries",
            Some(document(vec![statement(
                "Allow",
                &describe,
                "*",
                Some(json!({"Null": one_key(ABSENT_GLOBAL_KEY, "true")})),
            )])),
            Expect::Served,
        ),
        (
            "conditioned on the presence of a key no request here carries",
            Some(document(vec![statement(
                "Allow",
                &describe,
                "*",
                Some(json!({"Null": one_key(ABSENT_GLOBAL_KEY, "false")})),
            )])),
            Expect::NothingAllows,
        ),
        (
            "conditioned on the value of a key no request here carries",
            Some(document(vec![statement(
                "Allow",
                &describe,
                "*",
                Some(json!({"StringEquals": one_key(ABSENT_GLOBAL_KEY, "2026-01-01T00:00:00Z")})),
            )])),
            Expect::NothingAllows,
        ),
        (
            "conditioned on the caller's own user name",
            Some(document(vec![statement(
                "Allow",
                &describe,
                "*",
                Some(json!({"StringEquals": {"aws:username": USER_PLACEHOLDER}})),
            )])),
            Expect::Served,
        ),
        (
            "conditioned on another principal's user name",
            Some(document(vec![statement(
                "Allow",
                &describe,
                "*",
                Some(json!({"StringEquals": {"aws:username": "somebody-else"}})),
            )])),
            Expect::NothingAllows,
        ),
        (
            "an explicit deny beside a grant of everything",
            Some(document(vec![
                statement("Allow", &format!("{ACTION_PREFIX}:*"), "*", None),
                statement("Deny", &describe, "*", None),
            ])),
            Expect::ExplicitDeny,
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, policy, expect)) in rows.iter().enumerate() {
        let user = format!("asp-row-{index}");
        let policy = policy
            .as_ref()
            .map(|policy| policy.replace(USER_PLACEHOLDER, &user));
        let key = emulator.user_key(&user, policy.as_deref()).await;
        let (status, payload) = emulator
            .call(&key, "DescribeScalingPlans", &body_of("DescribeScalingPlans"))
            .await;
        check(
            case,
            &user_arn(&user),
            &describe,
            *expect,
            status,
            &payload,
        );
    }

    // The account's own published credential holds no IAM policies at all — the position
    // AWS account root credentials are in — so it is not bounded by this gate.
    let (status, payload) = emulator
        .call(
            ACCOUNT_KEY,
            "DescribeScalingPlans",
            &body_of("DescribeScalingPlans"),
        )
        .await;
    check(
        "the account's own published credential",
        engine::emulator_account_id(),
        &describe,
        Expect::Served,
        status,
        &payload,
    );
}

/// RULE: every operation is authorized as ITS OWN action, so a grant of one operation's
/// action covers that operation and no sibling, and a wildcard over this service's actions
/// covers them all.
#[tokio::test]
async fn each_operation_is_authorized_as_its_own_action() {
    let emulator = Emulator::new();
    let granted_operation = "DescribeScalingPlanResources";
    let narrow = emulator
        .user_key(
            "asp-narrow",
            Some(&document(vec![statement(
                "Allow",
                &action_of(granted_operation),
                "*",
                None,
            )])),
        )
        .await;
    let wide = emulator
        .user_key(
            "asp-wide",
            Some(&document(vec![statement(
                "Allow",
                &format!("{ACTION_PREFIX}:*"),
                "*",
                None,
            )])),
        )
        .await;

    for operation in OPERATIONS {
        let action = action_of(operation);
        let expect = if operation == granted_operation {
            Expect::Served
        } else {
            Expect::NothingAllows
        };
        let (status, payload) = emulator.call(&narrow, operation, &body_of(operation)).await;
        check(
            &format!("only {granted_operation} granted / {operation}"),
            &user_arn("asp-narrow"),
            &action,
            expect,
            status,
            &payload,
        );

        let (status, payload) = emulator.call(&wide, operation, &body_of(operation)).await;
        check(
            &format!("every action of this service granted / {operation}"),
            &user_arn("asp-wide"),
            &action,
            Expect::Served,
            status,
            &payload,
        );
    }
}

/// RULE: a refused call performs nothing, and granting the action on the same credential
/// lifts the refusal — proven by reading the plan back once the grant is there.
#[tokio::test]
async fn a_refused_mutation_writes_nothing_and_a_grant_lifts_the_refusal() {
    let emulator = Emulator::new();
    let writer = emulator.user_key("asp-writer", None).await;
    let create = action_of("CreateScalingPlan");

    let (status, payload) = emulator
        .call(&writer, "CreateScalingPlan", &body_of("CreateScalingPlan"))
        .await;
    check(
        "a create no statement allows",
        &user_arn("asp-writer"),
        &create,
        Expect::NothingAllows,
        status,
        &payload,
    );

    // Read as the account, which this gate does not bound: a refused create must have
    // stored nothing.
    let (status, payload) = emulator
        .call(
            ACCOUNT_KEY,
            "DescribeScalingPlans",
            &json!({"ScalingPlanNames": ["probe-plan"]}),
        )
        .await;
    assert_eq!(
        (status, &payload["ScalingPlans"]),
        (200, &json!([])),
        "case \"a refused create stores no plan\": expected an empty page, got {status} with \
         {payload}"
    );

    // The same credential, once the action is granted.
    emulator
        .put_user_policy(
            "asp-writer",
            &document(vec![statement("Allow", &format!("{ACTION_PREFIX}:*"), "*", None)]),
        )
        .await;
    let (status, payload) = emulator
        .call(&writer, "CreateScalingPlan", &body_of("CreateScalingPlan"))
        .await;
    assert_eq!(
        (status, payload.get("ScalingPlanVersion")),
        (200, Some(&json!(1))),
        "case \"the same create once the action is granted\": expected the plan at version 1, \
         got {status} with {payload}"
    );

    let (status, payload) = emulator
        .call(
            &writer,
            "DescribeScalingPlans",
            &json!({"ScalingPlanNames": ["probe-plan"]}),
        )
        .await;
    assert_eq!(
        (status, payload["ScalingPlans"][0]["ScalingPlanName"].as_str()),
        (200, Some("probe-plan")),
        "case \"the created plan reads back\": expected the plan the create stored, got \
         {status} with {payload}"
    );
}
