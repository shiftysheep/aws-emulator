// SPDX-License-Identifier: CC0-1.0

//! WHO may configure or read a table's auto scaling, driven end to end over this service's
//! own `awsJson1_0` wire protocol, so what is asserted is what a client sees.
//!
//! RULE: a request that configures a table's auto scaling, or reads a table's auto scaling
//! settings, makes this service call Application Auto Scaling on the CALLER'S behalf, so the
//! caller must itself hold the `application-autoscaling` permissions those calls need; a
//! principal whose identity-based policies do not grant one of them is refused with
//! `AccessDeniedException` (HTTP 403) naming the first missing permission, and the refused
//! call changes nothing. A request that touches no auto scaling is not held to those
//! permissions at all.
//!
//! The role, its policy and the session live in the IAM and STS stores of the SAME shared
//! engine those services' own handlers write, so the documents under test are the ones
//! `iam:PutRolePolicy` stores and the principal is the one `sts:GetCallerIdentity` answers
//! for the key the request signed with.
//!
//! The tables span what the rule generalises over: the operation (the configuring create,
//! update and restore, and the settings read), what the request asks of a capacity (turning
//! auto scaling on, turning it off, and saying nothing about it), the document in force (none
//! at all, this service's own actions only, each proper prefix of the actions the call
//! performs, an explicit deny beside an allow of everything, and an allow of the whole
//! Application Auto Scaling service), and the credential (the session's, and the account's
//! own published one).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ::serde_json::{json, Value};
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use ::smithy_server_runtime::MultiServiceRouter;

use super::{configuring_actions, SETTINGS_RESOURCE};
use crate::ops::types::{AutoScalingSettings, AutoScalingSpecification};

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// The access key id of the account's own published credential: a key neither STS nor IAM
/// holds a record for, which is the position AWS account root credentials are in.
const ACCOUNT_KEY_ID: &str = "AKIDEMULATOR";

/// The access key id of the assumed-role session the rows sign with.
const SESSION_KEY_ID: &str = "ASIAEXAMPLESESSION01";

/// The role that session is assumed from, the session's own name, and the name of the inline
/// policy the role carries.
const ROLE: &str = "keyspaces-operator";
const SESSION: &str = "keyspaces-session";
const POLICY_NAME: &str = "inline";

/// How long the seeded session lasts: an hour, STS's own default.
const SESSION_SECONDS: i32 = 3_600;

/// The keyspace and the table whose auto scaling the rows configure and read.
const KEYSPACE: &str = "scaling_ks";
const TABLE: &str = "scaling_tb";

/// How long a wait for a clock-owed status transition is given before the test gives up:
/// far longer than the span itself, so a loaded machine does not fail it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often that wait looks again.
const SETTLE_POLL: Duration = Duration::from_millis(50);

/// One emulator holding one shared engine, driven over HTTP exactly as the router does.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<::engine::InMemoryEngine>,
}

impl Emulator {
    fn start() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the emulator's own concern and is exercised elsewhere;
        // these requests carry a well-formed credential scope so they route, carry a region
        // and name the access key id whose principal is under test.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Call one operation as the principal `access_key_id` names.
    async fn call_as(&self, access_key_id: &str, operation: &str, body: Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method(::http::Method::POST)
            .uri("/")
            .header("host", format!("cassandra.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("KeyspacesService.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/cassandra/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=abc123"
                ),
            )
            .body(::bytes::Bytes::from(
                ::serde_json::to_vec(&body).expect("the test request body serializes"),
            ))
            .expect("a well-formed test request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(raw).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation as the account's own published credential.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        self.call_as(ACCOUNT_KEY_ID, operation, body).await
    }
}

/// The wire error code of a failure body: the `__type` member, stripped of any namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type member>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` member of a failure body.
fn error_message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message member>")
        .to_string()
}

/// The ARN the account holds the role under, which is the identity whose policies an
/// assumed-role session's request is judged on.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/{ROLE}",
        ::engine::emulator_account_id()
    )
}

/// The principal ARN the seeded session speaks for — what a refusal must name.
fn session_arn() -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{ROLE}/{SESSION}",
        ::engine::emulator_account_id()
    )
}

/// Record the role and the assumed-role session [`SESSION_KEY_ID`] speaks for, as
/// `iam:CreateRole` and `sts:AssumeRole` record them.
fn given_session(engine: &Arc<::engine::InMemoryEngine>) {
    let role_arn = role_arn();
    let iam_store = iam::service_state(&**engine).expect("the IAM store");
    iam_store.lock().roles.insert(
        iam::name_key(ROLE),
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: "/".to_string(),
            role_name: ROLE.to_string(),
            role_id: "AROAEXAMPLEKEYSPACES1".to_string(),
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
                account: ::engine::emulator_account_id().to_string(),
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

/// Attach `document` to the role as its inline policy, as `iam:PutRolePolicy` does; `None`
/// leaves the role with no policy at all.
fn given_role_policy(engine: &Arc<::engine::InMemoryEngine>, document: Option<&Value>) {
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    match document {
        None => {
            store.role_inline_policies.remove(&iam::name_key(ROLE));
        }
        Some(document) => {
            store.role_inline_policies.insert(
                iam::name_key(ROLE),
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
}

/// An identity-based document allowing exactly `actions` on every resource.
fn allowing(actions: &[&str]) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{"Effect": "Allow", "Action": actions, "Resource": "*"}],
    })
}

/// A document allowing everything but denying `action` outright.
fn allowing_everything_but(action: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {"Effect": "Allow", "Action": "*", "Resource": "*"},
            {"Effect": "Deny", "Action": action, "Resource": "*"},
        ],
    })
}

/// This service's own actions, which is all the refused principal of the recorded fault held.
fn this_services_actions() -> Vec<&'static str> {
    vec!["cassandra:*"]
}

/// This service's actions plus the named Application Auto Scaling ones.
fn also_allowing(auto_scaling: &[&str]) -> Vec<String> {
    let mut actions: Vec<String> = this_services_actions()
        .into_iter()
        .map(str::to_string)
        .collect();
    actions.extend(
        auto_scaling
            .iter()
            .map(|action| format!("application-autoscaling:{action}")),
    );
    actions
}

/// An `AutoScalingSettings` that turns auto scaling ON, which "you must specify
/// `minimumUnits`, `maximumUnits` and `scalingPolicy`" for.
fn enabled() -> Value {
    json!({
        "autoScalingDisabled": false,
        "minimumUnits": 1,
        "maximumUnits": 3,
        "scalingPolicy": {
            "targetTrackingScalingPolicyConfiguration": {"targetValue": 40.0},
        },
    })
}

/// The minimal schema the model accepts: one partition key drawn from two columns.
fn minimal_schema() -> Value {
    json!({
        "allColumns": [{"name": "pk", "type": "text"}, {"name": "payload", "type": "int"}],
        "partitionKeys": [{"name": "pk"}],
    })
}

/// A provisioned capacity specification, the only mode a table's capacities are provisioned
/// — and therefore auto scaled — in.
fn provisioned() -> Value {
    json!({"throughputMode": "PROVISIONED", "readCapacityUnits": 1, "writeCapacityUnits": 1})
}

/// Create the keyspace and the provisioned, auto-scaled table the rows act on, as the
/// account, and wait for the table to reach `ACTIVE`.
async fn given_active_auto_scaled_table(emulator: &Emulator) {
    let (status, body) = emulator
        .call("CreateKeyspace", json!({"keyspaceName": KEYSPACE}))
        .await;
    assert_eq!(
        status, 200,
        "case \"the keyspace the rows act in\": expected 200, got {status} {body}"
    );
    let (status, body) = emulator
        .call(
            "CreateTable",
            json!({
                "keyspaceName": KEYSPACE,
                "tableName": TABLE,
                "schemaDefinition": minimal_schema(),
                "capacitySpecification": provisioned(),
                "autoScalingSpecification": {"writeCapacityAutoScaling": enabled()},
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"the table the rows act on\": expected 200, got {status} {body}"
    );
    wait_until_active(emulator, TABLE).await;
}

/// Wait for a table to report `ACTIVE` — the status the clock owes it after a create — by
/// looking again until it does or a generous deadline passes.
async fn wait_until_active(emulator: &Emulator, table: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = emulator
            .call(
                "GetTable",
                json!({"keyspaceName": KEYSPACE, "tableName": table}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {table:?}: expected GetTable to answer 200 while waiting, got {status} {body}"
        );
        if body["status"] == json!(crate::state::TABLE_STATUS_ACTIVE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {table:?}: expected the table to reach {} before the deadline, it reports {}",
            crate::state::TABLE_STATUS_ACTIVE,
            body["status"]
        );
        ::tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// The table's auto scaling settings as the ACCOUNT reads them — the principal this gate does
/// not bound, so this read reports what a refused call did or did not change.
async fn settings_as_the_account(emulator: &Emulator, case: &str) -> Value {
    let (status, body) = emulator
        .call(
            "GetTableAutoScalingSettings",
            json!({"keyspaceName": KEYSPACE, "tableName": TABLE}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the account's own read to answer 200, got {status} {body}"
    );
    body["autoScalingSpecification"].clone()
}

/// The sentence a refusal naming `action` on `named_resource` states.
fn refusal_sentence(action: &str, named_resource: &str) -> String {
    format!(
        "User {} has no application-autoscaling:{action} permission on table {named_resource} \
         or any of its parents.",
        session_arn()
    )
}

/// One refused call: what the session asks for, and which permission the refusal names.
struct Refused {
    case: &'static str,
    /// The Application Auto Scaling actions the role holds BESIDE this service's own.
    held: &'static [&'static str],
    operation: &'static str,
    request: Value,
    /// The action the refusal names, and the resource it names it on.
    missing: &'static str,
    named_resource: String,
}

/// RULE: every request that configures or reads a table's auto scaling is refused unless the
/// caller holds each Application Auto Scaling permission the call performs, and the refusal
/// names the first one it does not hold.
#[tokio::test]
async fn an_auto_scaling_request_needs_the_permissions_the_service_performs_for_it() {
    let emulator = Emulator::start();
    given_session(&emulator.engine);
    given_active_auto_scaled_table(&emulator).await;
    let before = settings_as_the_account(&emulator, "the settings before any refusal").await;

    let disable = json!({
        "keyspaceName": KEYSPACE,
        "tableName": TABLE,
        "autoScalingSpecification": {"writeCapacityAutoScaling": {"autoScalingDisabled": true}},
    });
    let enable = json!({
        "keyspaceName": KEYSPACE,
        "tableName": TABLE,
        "autoScalingSpecification": {"readCapacityAutoScaling": enabled()},
    });
    let read = json!({"keyspaceName": KEYSPACE, "tableName": TABLE});
    let create = json!({
        "keyspaceName": KEYSPACE,
        "tableName": "scaling_tb_created",
        "schemaDefinition": minimal_schema(),
        "capacitySpecification": provisioned(),
        "autoScalingSpecification": {"writeCapacityAutoScaling": enabled()},
    });
    let restore = json!({
        "sourceKeyspaceName": KEYSPACE,
        "sourceTableName": TABLE,
        "targetKeyspaceName": KEYSPACE,
        "targetTableName": "scaling_tb_restored",
        "autoScalingSpecification": {"writeCapacityAutoScaling": enabled()},
    });

    let rows = vec![
        Refused {
            case: "a disable holding this service's actions only",
            held: &[],
            operation: "UpdateTable",
            request: disable.clone(),
            missing: "DescribeScalableTargets",
            named_resource: TABLE.to_string(),
        },
        Refused {
            case: "a settings read holding this service's actions only",
            held: &[],
            operation: "GetTableAutoScalingSettings",
            request: read.clone(),
            missing: "DescribeScalableTargets",
            named_resource: SETTINGS_RESOURCE.to_string(),
        },
        Refused {
            case: "an enable holding this service's actions only",
            held: &[],
            operation: "UpdateTable",
            request: enable.clone(),
            missing: "DescribeScalableTargets",
            named_resource: TABLE.to_string(),
        },
        Refused {
            case: "a create carrying auto scaling, holding this service's actions only",
            held: &[],
            operation: "CreateTable",
            request: create.clone(),
            missing: "DescribeScalableTargets",
            named_resource: "scaling_tb_created".to_string(),
        },
        Refused {
            case: "a restore carrying auto scaling, holding this service's actions only",
            held: &[],
            operation: "RestoreTable",
            request: restore.clone(),
            missing: "DescribeScalableTargets",
            named_resource: "scaling_tb_restored".to_string(),
        },
        Refused {
            case: "a settings read holding the target describe alone",
            held: &["DescribeScalableTargets"],
            operation: "GetTableAutoScalingSettings",
            request: read.clone(),
            missing: "DescribeScalingPolicies",
            named_resource: SETTINGS_RESOURCE.to_string(),
        },
        Refused {
            case: "an enable holding the target describe alone",
            held: &["DescribeScalableTargets"],
            operation: "UpdateTable",
            request: enable.clone(),
            missing: "RegisterScalableTarget",
            named_resource: TABLE.to_string(),
        },
        Refused {
            case: "an enable holding the describe and the registration",
            held: &["DescribeScalableTargets", "RegisterScalableTarget"],
            operation: "UpdateTable",
            request: enable.clone(),
            missing: "PutScalingPolicy",
            named_resource: TABLE.to_string(),
        },
        Refused {
            case: "a disable holding the target describe alone",
            held: &["DescribeScalableTargets"],
            operation: "UpdateTable",
            request: disable.clone(),
            missing: "DeregisterScalableTarget",
            named_resource: TABLE.to_string(),
        },
    ];

    for row in &rows {
        let held = also_allowing(row.held);
        let actions: Vec<&str> = held.iter().map(String::as_str).collect();
        given_role_policy(&emulator.engine, Some(&allowing(&actions)));
        let (status, body) = emulator
            .call_as(SESSION_KEY_ID, row.operation, row.request.clone())
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (403, "AccessDeniedException"),
            "case {:?}: expected 403 AccessDeniedException, got {status} {body}",
            row.case
        );
        assert_eq!(
            error_message(&body),
            refusal_sentence(row.missing, &row.named_resource),
            "case {:?}: expected the refusal to name the missing permission, got {}",
            row.case,
            error_message(&body)
        );
    }

    // A principal with no policy at all, and one whose grant an explicit deny covers, are
    // refused the same way — the decision is IAM's own, not a second reading of it.
    for (case, document) in [
        ("a principal carrying no policy at all", None),
        (
            "a grant an explicit deny covers",
            Some(allowing_everything_but(
                "application-autoscaling:DescribeScalableTargets",
            )),
        ),
    ] {
        given_role_policy(&emulator.engine, document.as_ref());
        let (status, body) = emulator
            .call_as(SESSION_KEY_ID, "GetTableAutoScalingSettings", read.clone())
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (403, "AccessDeniedException"),
            "case {case:?}: expected 403 AccessDeniedException, got {status} {body}"
        );
        assert_eq!(
            error_message(&body),
            refusal_sentence("DescribeScalableTargets", SETTINGS_RESOURCE),
            "case {case:?}: expected the refusal to name the missing permission, got {}",
            error_message(&body)
        );
    }

    // Nothing any of those refusals asked for was performed: the registered scalable target
    // is exactly as it was.
    let after = settings_as_the_account(&emulator, "the settings after every refusal").await;
    assert_eq!(
        after, before,
        "case \"a refused call changes nothing\": expected the settings to be untouched, got \
         {after} after {before}"
    );
}

/// RULE: a principal that DOES hold the Application Auto Scaling permissions is served, and
/// the configuration it asked for is applied.
#[tokio::test]
async fn a_principal_holding_the_permissions_is_served() {
    let emulator = Emulator::start();
    given_session(&emulator.engine);
    given_active_auto_scaled_table(&emulator).await;
    given_role_policy(
        &emulator.engine,
        Some(&allowing(&["cassandra:*", "application-autoscaling:*"])),
    );

    let (status, body) = emulator
        .call_as(
            SESSION_KEY_ID,
            "GetTableAutoScalingSettings",
            json!({"keyspaceName": KEYSPACE, "tableName": TABLE}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"a permitted settings read\": expected 200, got {status} {body}"
    );
    assert_eq!(
        body["autoScalingSpecification"]["writeCapacityAutoScaling"]["maximumUnits"],
        json!(3),
        "case \"a permitted settings read\": expected the stored window, got {body}"
    );

    let (status, body) = emulator
        .call_as(
            SESSION_KEY_ID,
            "UpdateTable",
            json!({
                "keyspaceName": KEYSPACE,
                "tableName": TABLE,
                "autoScalingSpecification": {
                    "writeCapacityAutoScaling": {"autoScalingDisabled": true},
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"a permitted disable\": expected 200, got {status} {body}"
    );
    // The disable landed: the capacity's scalable target is gone, which is what the settings
    // report as auto scaling turned off for it.
    let settings = settings_as_the_account(&emulator, "a permitted disable").await;
    assert_eq!(
        settings["writeCapacityAutoScaling"]["autoScalingDisabled"],
        json!(true),
        "case \"a permitted disable\": expected the disable to be applied, got {settings}"
    );
}

/// RULE: the permissions are needed by a request that touches auto scaling, and by no other —
/// a request that configures another setting, or reads the table itself, is served to a
/// principal holding this service's own actions alone.
#[tokio::test]
async fn a_request_that_touches_no_auto_scaling_is_not_held_to_those_permissions() {
    let emulator = Emulator::start();
    given_session(&emulator.engine);
    given_active_auto_scaled_table(&emulator).await;
    given_role_policy(&emulator.engine, Some(&allowing(&this_services_actions())));

    // (case, the operation, the request that names no auto scaling)
    let rows = vec![
        (
            "a read of the table itself",
            "GetTable",
            json!({"keyspaceName": KEYSPACE, "tableName": TABLE}),
        ),
        (
            "an update of another setting",
            "UpdateTable",
            json!({
                "keyspaceName": KEYSPACE,
                "tableName": TABLE,
                "pointInTimeRecovery": {"status": "ENABLED"},
            }),
        ),
        (
            "a create carrying no auto scaling",
            "CreateTable",
            json!({
                "keyspaceName": KEYSPACE,
                "tableName": "plain_tb",
                "schemaDefinition": minimal_schema(),
                "capacitySpecification": provisioned(),
            }),
        ),
    ];
    for (case, operation, request) in rows {
        let (status, body) = emulator.call_as(SESSION_KEY_ID, operation, request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the call to be served, got {status} {body}"
        );
    }
}

/// RULE: the actions a configuring request needs are the calls it makes the service perform —
/// the describe it always takes, plus the registration and policy write that turn a capacity's
/// auto scaling on, or the deregistration that turns it off.
#[test]
fn the_actions_a_configuring_request_needs_are_the_calls_it_performs() {
    let on = AutoScalingSettings {
        auto_scaling_disabled: false,
        minimum_units: Some(1),
        maximum_units: Some(3),
        scaling_policy: None,
    };
    let off = AutoScalingSettings {
        auto_scaling_disabled: true,
        ..on.clone()
    };
    // (case, the specification the request carries, the actions it performs in order)
    let rows: Vec<(&str, AutoScalingSpecification, Vec<&str>)> = vec![
        (
            "a capacity turned on",
            AutoScalingSpecification {
                read_capacity_auto_scaling: None,
                write_capacity_auto_scaling: Some(on.clone()),
            },
            vec![
                "DescribeScalableTargets",
                "RegisterScalableTarget",
                "PutScalingPolicy",
            ],
        ),
        (
            "a capacity turned off",
            AutoScalingSpecification {
                read_capacity_auto_scaling: None,
                write_capacity_auto_scaling: Some(off.clone()),
            },
            vec!["DescribeScalableTargets", "DeregisterScalableTarget"],
        ),
        (
            "both capacities turned on",
            AutoScalingSpecification {
                read_capacity_auto_scaling: Some(on.clone()),
                write_capacity_auto_scaling: Some(on.clone()),
            },
            vec![
                "DescribeScalableTargets",
                "RegisterScalableTarget",
                "PutScalingPolicy",
            ],
        ),
        (
            "one capacity on and the other off",
            AutoScalingSpecification {
                read_capacity_auto_scaling: Some(on.clone()),
                write_capacity_auto_scaling: Some(off.clone()),
            },
            vec![
                "DescribeScalableTargets",
                "RegisterScalableTarget",
                "PutScalingPolicy",
                "DeregisterScalableTarget",
            ],
        ),
        (
            "a specification naming no capacity",
            AutoScalingSpecification {
                read_capacity_auto_scaling: None,
                write_capacity_auto_scaling: None,
            },
            vec!["DescribeScalableTargets"],
        ),
    ];
    for (case, configured, expected) in rows {
        let actual = configuring_actions(&configured);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}
