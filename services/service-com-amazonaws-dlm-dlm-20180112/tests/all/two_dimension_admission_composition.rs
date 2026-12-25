// SPDX-License-Identifier: CC0-1.0

//! How the two-dimension admission of a policy's configuration is COMPOSED —
//! which dimension is asked first and which one a refusal names — as
//! `CreateLifecyclePolicy` and `UpdateLifecyclePolicy` both answer it, end to end
//! over HTTP.
//!
//! The rule under test: "The set of valid parameters depends on the combination
//! of policy type and target resource type" (`smithy_query(query="shape",
//! shape="Parameters")`), so one configuration is judged on BOTH facts about the
//! policy it is written for — the resource type it targets and the type it
//! manages — with the target asked first, and the first of them to refuse
//! answers, naming that fact and the members refused for it alone. Both write
//! paths judge through that one composition, so a create and an update refuse the
//! same dimension of the same configuration, word for word, and a member both
//! facts admit is applied by either and reported by a later read.
//!
//! Every case drives the router, so each one exercises routing,
//! deserialization, the handler, the persisted record and serialization — the
//! path a client takes. The rows differ along what the composition generalises
//! over: which dimension refuses (the target alone, the type alone, both at
//! once, neither), which member is stated, the structure of the configuration
//! that carries it, and the value's type.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests are signed for.
const REGION: &str = "us-east-2";

/// The two `PolicyTypeValues` members a scheduled custom policy manages its
/// resources under: "Specify `EBS_SNAPSHOT_MANAGEMENT` to create a lifecycle
/// policy that manages the lifecycle of Amazon EBS snapshots. Specify
/// `IMAGE_MANAGEMENT` to create a lifecycle policy that manages the lifecycle of
/// EBS-backed AMIs" (`smithy_query(query="shape", shape="PolicyTypeValues")`).
const SNAPSHOT_POLICY_TYPE: &str = "EBS_SNAPSHOT_MANAGEMENT";
const IMAGE_POLICY_TYPE: &str = "IMAGE_MANAGEMENT";

/// Both `ResourceTypeValues` members a custom policy targets
/// (`smithy_query(query="shape", shape="ResourceTypeValues")`).
const VOLUME_TARGET: &str = "VOLUME";
const INSTANCE_TARGET: &str = "INSTANCE";

/// The modelled client error a refused parameter is answered with, its
/// `@httpError` status and its `Code`.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// A creation frequency a schedule that archives its snapshots may run at: the
/// cron form naming the first day of every month. A schedule carrying an
/// `ArchiveRule` creates at least every 28 days, which no interval form states,
/// so every row below states its frequency as that expression.
const MONTHLY_CRON: &str = "cron(0 0 1 * ? *)";

/// An `ExecutionRoleArn` satisfying `^arn:aws(-[a-z]{1,3}){0,2}:iam::\d+:role/`
/// in the emulator's own account, so `iam:PassRole` is granted.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/AWSDataLifecycleManagerDefaultRole",
        engine::emulator_account_id()
    )
}

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn policy_id(&self) -> String {
        self.body["PolicyId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    fn message(&self) -> &str {
        self.body["Message"]
            .as_str()
            .or_else(|| self.body["message"].as_str())
            .unwrap_or_default()
    }
}

/// A SigV4 credential scope naming this service — what routes the request to dlm.
fn signed_for(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/dlm/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("dlm.{REGION}.amazonaws.com"))
        .header("authorization", signed_for(REGION));
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// `CreateLifecyclePolicy` with `details` as the configuration.
async fn create(router: &MultiServiceRouter, description: &str, details: &Value) -> Answer {
    call(
        router,
        "POST",
        "/policies",
        Some(json!({
            "ExecutionRoleArn": role_arn(),
            "Description": description,
            "State": "ENABLED",
            "PolicyDetails": details,
        })),
    )
    .await
}

/// `UpdateLifecyclePolicy`, replacing the policy's configuration.
async fn update(router: &MultiServiceRouter, id: &str, details: &Value) -> Answer {
    call(
        router,
        "PATCH",
        &format!("/policies/{id}"),
        Some(json!({"PolicyDetails": details})),
    )
    .await
}

/// The configuration `GetLifecyclePolicy` reports for `id`.
async fn read_details(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let answer = call(router, "GET", &format!("/policies/{id}"), None).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200 from GetLifecyclePolicy, got {} with {:?}",
        answer.status, answer.body
    );
    at(&answer.body, "/Policy/PolicyDetails")
}

fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// Which fact about the policy a refusal is about, as the refusal names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dimension {
    /// The resource type the policy TARGETS, the dimension asked first.
    Target,
    /// The type the policy MANAGES, asked second.
    Type,
}

impl Dimension {
    /// The deciding member as the refusal names it.
    fn deciding_member(self) -> &'static str {
        match self {
            Dimension::Target => "Resource Type",
            Dimension::Type => "Policy Type",
        }
    }

    /// The other dimension of the family, which the refusal must not name once
    /// this one has answered.
    fn other(self) -> Dimension {
        match self {
            Dimension::Target => Dimension::Type,
            Dimension::Type => Dimension::Target,
        }
    }
}

/// One configuration member stated for a policy of a given type and target,
/// beside the dimension that must answer for it.
struct Row {
    case: &'static str,
    /// The `PolicyTypeValues` member the policy manages its resources under.
    policy_type: &'static str,
    /// The `ResourceTypeValues` member it targets.
    target: &'static str,
    /// The JSON pointer, inside the configuration, of the structure that carries
    /// the member.
    parent: &'static str,
    /// The member's own wire name, which is the parameter name a refusal reports
    /// it by.
    member: &'static str,
    /// The value the request states for it.
    value: Value,
    /// The dimension that must refuse this combination, or `None` when both
    /// facts admit the member.
    refused_by: Option<Dimension>,
}

/// The rows: a member refused by the target alone, by the type alone, by BOTH at
/// once (where the composition's order is what decides which one answers), and by
/// neither.
///
/// The admission each row expects is the member's own documented sentence
/// (`smithy_query(query="shape", shape="Schedule")`,
/// `smithy_query(query="shape", shape="CreateRule")` and
/// `smithy_query(query="shape", shape="Parameters")`):
/// `CreateRule$Scripts` is "[Custom snapshot policies that target instances
/// only]", `Schedule$ArchiveRule` "[Custom snapshot policies that target volumes
/// only]", `Schedule$FastRestoreRule` "[Custom snapshot policies only]",
/// `Parameters$ExcludeBootVolume` "[Custom snapshot policies that target
/// instances only]" and `Parameters$NoReboot` "[Custom AMI policies only]".
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The target refuses, the type admits: a snapshot policy may state
            // `Scripts`, a policy targeting volumes may not.
            case: "Scripts on a snapshot policy targeting volumes",
            policy_type: SNAPSHOT_POLICY_TYPE,
            target: VOLUME_TARGET,
            parent: "/Schedules/0/CreateRule",
            member: "Scripts",
            value: json!([{"ExecutionHandler": "AWS_VSS_BACKUP"}]),
            refused_by: Some(Dimension::Target),
        },
        Row {
            // The same half of the family in the other direction: the member
            // documented for volumes, on an instance-targeting snapshot policy.
            case: "an ArchiveRule on a snapshot policy targeting instances",
            policy_type: SNAPSHOT_POLICY_TYPE,
            target: INSTANCE_TARGET,
            parent: "/Schedules/0",
            member: "ArchiveRule",
            value: json!({"RetainRule": {"RetentionArchiveTier": {"Count": 90}}}),
            refused_by: Some(Dimension::Target),
        },
        Row {
            // The type refuses, the target admits: no target restricts
            // `NoReboot`, which only an AMI policy may state.
            case: "NoReboot on a snapshot policy targeting instances",
            policy_type: SNAPSHOT_POLICY_TYPE,
            target: INSTANCE_TARGET,
            parent: "/Parameters",
            member: "NoReboot",
            value: json!(true),
            refused_by: Some(Dimension::Type),
        },
        Row {
            // The same half in the other direction, on a member nested in a
            // schedule: no target restricts a `FastRestoreRule`, which only a
            // snapshot policy may state.
            case: "a FastRestoreRule on an AMI policy targeting instances",
            policy_type: IMAGE_POLICY_TYPE,
            target: INSTANCE_TARGET,
            parent: "/Schedules/0",
            member: "FastRestoreRule",
            value: json!({"Count": 1, "AvailabilityZones": ["us-east-2a"]}),
            refused_by: Some(Dimension::Type),
        },
        Row {
            // BOTH facts refuse it — "[Custom snapshot policies that target
            // volumes only]" on an AMI policy targeting instances — so the
            // composition's order decides: the target answers.
            case: "an ArchiveRule on an AMI policy targeting instances",
            policy_type: IMAGE_POLICY_TYPE,
            target: INSTANCE_TARGET,
            parent: "/Schedules/0",
            member: "ArchiveRule",
            value: json!({"RetainRule": {"RetentionArchiveTier": {"Count": 90}}}),
            refused_by: Some(Dimension::Target),
        },
        Row {
            // Both refuse again, with the admitted sets the other way round.
            case: "Scripts on an AMI policy targeting volumes",
            policy_type: IMAGE_POLICY_TYPE,
            target: VOLUME_TARGET,
            parent: "/Schedules/0/CreateRule",
            member: "Scripts",
            value: json!([{"ExecutionHandler": "AWS_VSS_BACKUP"}]),
            refused_by: Some(Dimension::Target),
        },
        Row {
            // And once more for a member of `Parameters`, so the composition is
            // driven over each structure a configuration nests.
            case: "ExcludeBootVolume on an AMI policy targeting volumes",
            policy_type: IMAGE_POLICY_TYPE,
            target: VOLUME_TARGET,
            parent: "/Parameters",
            member: "ExcludeBootVolume",
            value: json!(true),
            refused_by: Some(Dimension::Target),
        },
        Row {
            // Neither refuses: the combination the member is documented for.
            case: "Scripts on a snapshot policy targeting instances",
            policy_type: SNAPSHOT_POLICY_TYPE,
            target: INSTANCE_TARGET,
            parent: "/Schedules/0/CreateRule",
            member: "Scripts",
            value: json!([{"ExecutionHandler": "AWS_VSS_BACKUP"}]),
            refused_by: None,
        },
        Row {
            case: "an ArchiveRule on a snapshot policy targeting volumes",
            policy_type: SNAPSHOT_POLICY_TYPE,
            target: VOLUME_TARGET,
            parent: "/Schedules/0",
            member: "ArchiveRule",
            value: json!({"RetainRule": {"RetentionArchiveTier": {"Count": 90}}}),
            refused_by: None,
        },
        Row {
            case: "NoReboot on an AMI policy targeting instances",
            policy_type: IMAGE_POLICY_TYPE,
            target: INSTANCE_TARGET,
            parent: "/Parameters",
            member: "NoReboot",
            value: json!(true),
            refused_by: None,
        },
    ]
}

/// A complete custom configuration of `policy_type` targeting `target`, WITHOUT
/// the row's member: one schedule creating monthly (the frequency an archiving
/// schedule runs at, stated for every row so the rows differ in the member
/// alone) and, for a row stating a member of `Parameters`, that structure.
fn base_details(row: &Row) -> Value {
    let mut details = json!({
        "PolicyType": row.policy_type,
        // `ResourceTypeValuesList` is `@length(min: 1, max: 1)`, so a custom
        // policy targets exactly one resource type.
        "ResourceTypes": [row.target],
        "TargetTags": [{"Key": "backup", "Value": "monthly"}],
        "Schedules": [{
            "Name": "monthly",
            "CreateRule": {"CronExpression": MONTHLY_CRON},
            "RetainRule": {"Count": 2},
        }],
    });
    if row.parent == "/Parameters" {
        details["Parameters"] = json!({});
    }
    details
}

/// `base` with the row's member stated inside the structure its pointer names.
fn stating(mut base: Value, row: &Row) -> Value {
    let holder = base
        .pointer_mut(row.parent)
        .expect("the base configuration carries the member's parent structure");
    holder[row.member] = row.value.clone();
    base
}

/// The fact value the dimension that answers names in braces.
fn stated_fact(row: &Row, dimension: Dimension) -> &'static str {
    match dimension {
        Dimension::Target => row.target,
        Dimension::Type => row.policy_type,
    }
}

/// The refusal this service words for a member the policy does not admit: the
/// fixed text, the fact that decided it wrapped in braces, and the parameter name
/// of each member refused.
fn invalid_for(deciding_member: &str, stated: &str, members: &[&str]) -> String {
    format!(
        "The following parameter(s) are invalid for {deciding_member} {{{stated}}}: {}",
        members.join(", ")
    )
}

/// Assert `answer` is the modelled refusal of `row` by `dimension`, and names
/// neither the other dimension nor a structured parameter list.
fn assert_refused_by(case: &str, answer: &Answer, row: &Row, dimension: Dimension) {
    assert_eq!(
        answer.status, INVALID_REQUEST_STATUS,
        "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with {:?}",
        answer.status, answer.body
    );
    assert!(
        answer.error_code().ends_with(INVALID_REQUEST_EXCEPTION),
        "case {case:?}: expected the modelled {INVALID_REQUEST_EXCEPTION}, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        at(&answer.body, "/Code"),
        json!(INVALID_PARAMETER_CODE),
        "case {case:?}: expected Code {INVALID_PARAMETER_CODE:?}, got {:?}",
        at(&answer.body, "/Code")
    );
    let expected = invalid_for(
        dimension.deciding_member(),
        stated_fact(row, dimension),
        &[row.member],
    );
    assert_eq!(
        answer.message(),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.message()
    );
    assert!(
        !answer.message().contains(dimension.other().deciding_member()),
        "case {case:?}: the dimension asked first must answer alone, but the refusal also names \
         {:?}: {:?}",
        dimension.other().deciding_member(),
        answer.message()
    );
    // Neither structured list: the members refused are not parameters of the
    // request itself, and none of them was omitted or stated beside a parameter
    // it cannot be combined with.
    for list in ["RequiredParameters", "MutuallyExclusiveParameters"] {
        let reported = at(&answer.body, &format!("/{list}"));
        assert_eq!(
            reported,
            Value::Null,
            "case {case:?}: {list} must be absent, got {reported:?}"
        );
    }
}

/// RULE — one configuration is judged on both facts about the policy it is
/// written for, the target first, and a create and an update of a policy of that
/// very shape answer the same dimension with the same words. A member both facts
/// admit is applied by either and reported by a later read.
///
/// Every row is driven through both write paths: the create states the whole
/// configuration at once, the update patches the same member onto a policy of the
/// same type and target.
#[tokio::test]
async fn both_write_paths_compose_the_two_dimensions_alike() {
    let router = emulator();
    for row in rows() {
        let case = row.case;
        let base = base_details(&row);
        let stated = stating(base.clone(), &row);

        // The create of the whole configuration at once.
        let created = create(&router, case, &stated).await;

        // And the update that would reach it in two steps: a policy of the same
        // type and target, patched with the same member.
        let subject = create(&router, case, &base).await;
        assert_eq!(
            subject.status, 200,
            "case {case:?}: the subject policy must be created, got {} with {:?}",
            subject.status, subject.body
        );
        let id = subject.policy_id();
        let stored_before = read_details(&router, case, &id).await;
        let patched = update(&router, &id, &stated).await;

        let pointer = format!("{}/{}", row.parent, row.member);
        match row.refused_by {
            Some(dimension) => {
                assert_refused_by(case, &created, &row, dimension);
                assert_refused_by(case, &patched, &row, dimension);
                assert_eq!(
                    created.message(),
                    patched.message(),
                    "case {case:?}: both write paths must compose one refusal; the create said \
                     {:?} and the update said {:?}",
                    created.message(),
                    patched.message()
                );
                let stored = read_details(&router, case, &id).await;
                assert_eq!(
                    stored, stored_before,
                    "case {case:?}: a refused update must leave the stored configuration \
                     unchanged, it became {stored:?}"
                );
            }
            None => {
                assert_eq!(
                    created.status, 200,
                    "case {case:?}: expected HTTP 200 from the create, got {} with {:?}",
                    created.status, created.body
                );
                let stored = read_details(&router, case, &created.policy_id()).await;
                assert_eq!(
                    at(&stored, &pointer),
                    row.value,
                    "case {case:?}: expected {pointer} to report {:?} after the create, got {:?}",
                    row.value,
                    at(&stored, &pointer)
                );
                assert_eq!(
                    patched.status, 200,
                    "case {case:?}: expected HTTP 200 from the update, got {} with {:?}",
                    patched.status, patched.body
                );
                let stored = read_details(&router, case, &id).await;
                assert_eq!(
                    at(&stored, &pointer),
                    row.value,
                    "case {case:?}: expected {pointer} to report {:?} after the update, got {:?}",
                    row.value,
                    at(&stored, &pointer)
                );
            }
        }
    }
}

/// And the order itself: a configuration stating one member each dimension
/// refuses on its own is refused for the TARGET alone, by both write paths, since
/// that dimension is asked first and the first one to refuse answers for its fact
/// and its members only.
#[tokio::test]
async fn the_target_dimension_answers_before_the_policy_type_dimension() {
    let router = emulator();
    // A snapshot policy targeting instances, which admits each member on the
    // dimension the OTHER one refuses it on: `ArchiveRule` is "[Custom snapshot
    // policies that target volumes only]", so the target refuses it and the type
    // admits it, while `NoReboot` is "[Custom AMI policies only]" and no target
    // restricts it, so the type refuses it and the target admits it.
    let row = Row {
        case: "an ArchiveRule refused for the target beside a NoReboot refused for the type",
        policy_type: SNAPSHOT_POLICY_TYPE,
        target: INSTANCE_TARGET,
        parent: "/Schedules/0",
        member: "ArchiveRule",
        value: json!({"RetainRule": {"RetentionArchiveTier": {"Count": 90}}}),
        refused_by: Some(Dimension::Target),
    };
    let case = row.case;
    let base = base_details(&row);

    /// The member the policy TYPE refuses, stated beside the one the target
    /// refuses: "[Custom AMI policies only]" on a snapshot policy.
    const TYPE_REFUSED_MEMBER: &str = "NoReboot";

    // The configuration both paths judge: the base plus the member each dimension
    // refuses.
    let mut stated = stating(base.clone(), &row);
    stated["Parameters"] = json!({TYPE_REFUSED_MEMBER: true});

    let created = create(&router, case, &stated).await;
    assert_refused_by(case, &created, &row, Dimension::Target);

    let subject = create(&router, case, &base).await;
    assert_eq!(
        subject.status, 200,
        "case {case:?}: the subject policy must be created, got {} with {:?}",
        subject.status, subject.body
    );
    let id = subject.policy_id();
    let stored_before = read_details(&router, case, &id).await;
    let patched = update(&router, &id, &stated).await;
    assert_refused_by(case, &patched, &row, Dimension::Target);
    // The member the SECOND dimension would have refused is named by neither
    // answer: the first dimension to refuse answers for its own members alone.
    for (path, answer) in [("create", &created), ("update", &patched)] {
        assert!(
            !answer.message().contains(TYPE_REFUSED_MEMBER),
            "case {case:?}: the {path} must name the target's members alone, not \
             {TYPE_REFUSED_MEMBER:?}: {:?}",
            answer.message()
        );
    }
    assert_eq!(
        created.message(),
        patched.message(),
        "case {case:?}: both write paths must ask the dimensions in the same order; the create \
         said {:?} and the update said {:?}",
        created.message(),
        patched.message()
    );
    assert_eq!(
        read_details(&router, case, &id).await,
        stored_before,
        "case {case:?}: a refused update must leave the stored configuration unchanged"
    );
}
