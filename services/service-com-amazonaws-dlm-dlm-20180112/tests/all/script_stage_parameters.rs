// SPDX-License-Identifier: CC0-1.0

//! Which of a script set's own parameters the stages it runs at admit, end to
//! end over HTTP.
//!
//! The rule under test: a script set of a schedule's creation rule may state the
//! parameter that says what to do when the PRE script fails only if it runs a
//! pre script; a set that runs a post script only must omit it, and a create or
//! an update stating it there is refused with `InvalidRequestException` (HTTP
//! 400, `Code` `InvalidParameter`) before anything is stored or changed. Every
//! other script set — one that names the pre stage, one that names both stages,
//! and one that states no stages at all — is accepted and read back.
//!
//! The sentence is `Script$ExecuteOperationOnScriptFailure`'s own
//! (`smithy_query(query="doc", shape="Script",
//! member="ExecuteOperationOnScriptFailure")`): "This parameter is supported only
//! if you run a pre script. If you run a post script only, omit this parameter."
//! Nothing in the model expresses it — the parameter is a plain boolean and
//! `Stages` a list of `StageValues` (`smithy_query(query="shape",
//! shape="Script,StagesList,StageValues")`) — so the relation between the two
//! members is a cross-member rule the handler enforces.
//!
//! The rows span the class rather than the one script set an issue cited: every
//! subset of the two `StageValues` members as the stated stages (`PRE`, `POST`,
//! both, and both in the other order), the stated stages repeated up to
//! `StagesList`'s `@length(max: 2)`, the member omitted so the documented default
//! "PRE and POST" applies, BOTH boolean values of the bounded parameter, and the
//! two sibling parameters of the same structure whose documentation keys on no
//! stage at all (`ExecutionTimeout`, `MaximumRetryCount`) stated beside a
//! post-script-only set, where they are accepted. Each row is driven through both
//! write paths (the create and the update, which share one rule engine), as the
//! only schedule and as a later element of `Schedules`, and every refusal is
//! checked to have stored and changed nothing.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests are signed for.
const REGION: &str = "eu-central-1";

/// The modelled client error this service answers for a refused parameter, its
/// `@httpError` status and its `Code`.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// Both members of `StageValues`, from
/// `smithy_query(query="shape", shape="StageValues")`.
const PRE_STAGE: &str = "PRE";
const POST_STAGE: &str = "POST";

/// The parameter the sentence bounds, as a refusal names it.
const BOUNDED_PARAMETER: &str = "ExecuteOperationOnScriptFailure";

/// The SSM document a script set runs, spelled in what
/// `ExecutionHandler`'s `@pattern` admits
/// (`smithy_query(query="shape", shape="Script")`).
const EXECUTION_HANDLER: &str = "AWSEC2-CreateVssSnapshot";

/// The name the schedule under test carries, so a refusal can be seen to blame
/// it and not another schedule of the same policy.
const SUBJECT_SCHEDULE: &str = "under-test";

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
    fn policy(&self) -> &Value {
        &self.body["Policy"]
    }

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

async fn create(router: &MultiServiceRouter, request: Value) -> Answer {
    call(router, "POST", "/policies", Some(request)).await
}

async fn get(router: &MultiServiceRouter, id: &str) -> Answer {
    call(router, "GET", &format!("/policies/{id}"), None).await
}

async fn update(router: &MultiServiceRouter, id: &str, request: Value) -> Answer {
    call(router, "PATCH", &format!("/policies/{id}"), Some(request)).await
}

/// How many policies the store holds, read through `GetLifecyclePolicies`.
async fn policy_count(router: &MultiServiceRouter) -> usize {
    call(router, "GET", "/policies", None).await.body["Policies"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// True when `stored` carries everything `stated` states: every member of an
/// object and every element of a list, compared the same way. Members the
/// service MATERIALIZES on top of what a request stated (a creation rule's
/// `Location`, the zero interval of a cron-driven rule) are left out of the
/// comparison, since this file is about the script set's own members.
fn carries(stored: &Value, stated: &Value) -> bool {
    match (stored, stated) {
        (Value::Object(stored), Value::Object(stated)) => stated
            .iter()
            .all(|(member, value)| stored.get(member).is_some_and(|held| carries(held, value))),
        (Value::Array(stored), Value::Array(stated)) => {
            stored.len() == stated.len()
                && stored
                    .iter()
                    .zip(stated)
                    .all(|(held, value)| carries(held, value))
        }
        (held, value) => held == value,
    }
}

/// A create request carrying `configuration` on top of the three members the
/// model marks `@required`. The description is spelled in the characters
/// `PolicyDescription`'s `@pattern(^[0-9A-Za-z _-]+$)` admits and clipped to its
/// `@length(max: 500)`, so a case name is never what is refused.
fn create_request(description: &str, configuration: Value) -> Value {
    let spelled: String = description
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, ' ' | '_' | '-') {
                character
            } else {
                '-'
            }
        })
        .take(500)
        .collect();
    json!({
        "ExecutionRoleArn": role_arn(),
        "Description": spelled,
        "State": "ENABLED",
        "PolicyDetails": configuration,
    })
}

/// A complete custom snapshot policy configuration carrying `schedules` and
/// targeting the resource type the script set is admitted for: `CreateRule$Scripts`
/// is "[Custom snapshot policies that target instances only]"
/// (`smithy_query(query="shape", shape="CreateRule")`).
fn instance_snapshot_details(schedules: Vec<Value>) -> Value {
    json!({
        "PolicyType": "EBS_SNAPSHOT_MANAGEMENT",
        "ResourceTypes": ["INSTANCE"],
        "TargetTags": [{"Key": "backup", "Value": "daily"}],
        "Schedules": schedules,
    })
}

/// A schedule this service accepts, carrying no script set at all.
fn good_schedule(name: &str) -> Value {
    json!({
        "Name": name,
        "CreateRule": {"Interval": 12, "IntervalUnit": "HOURS"},
        "RetainRule": {"Count": 2},
    })
}

/// What the service owes one request.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Owed {
    /// The script set states only parameters its stages admit, so the request is
    /// applied.
    Accepted,
    /// Refused, naming the bounded parameter and the value it carried.
    Refused { stated: bool },
}

/// One script set under test: the stages it states (or none), the rest of the
/// members it carries, and what the service owes.
struct ScriptCase {
    case: String,
    script: Value,
    owed: Owed,
}

/// The script set a row drives: `ExecutionHandler` (the one `@required` member)
/// plus `members`, with `Stages` stated only when the row states them.
fn script(stages: Option<Vec<&str>>, members: Value) -> Value {
    let mut script = json!({"ExecutionHandler": EXECUTION_HANDLER});
    if let Some(stages) = stages {
        script["Stages"] = json!(stages);
    }
    if let Value::Object(members) = members {
        for (member, value) in members {
            script[member] = value;
        }
    }
    script
}

/// Assert `answer` satisfies `owed`.
fn assert_owed(case: &str, answer: &Answer, owed: &Owed) {
    match owed {
        Owed::Accepted => assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        ),
        Owed::Refused { stated } => {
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
            let message = answer.message();
            // The refusal names the parameter the caller has to remove, down to
            // the script set carrying it, the schedule carrying that, the value
            // the request stated, and the documented sentence.
            for named in [
                format!("CreateRule.Scripts[1].{BOUNDED_PARAMETER}"),
                format!("{{{SUBJECT_SCHEDULE}}}"),
                stated.to_string(),
                "supported only if you run a pre script".to_string(),
                "If you run a post script only, omit this parameter.".to_string(),
            ] {
                assert!(
                    message.contains(&named),
                    "case {case:?}: the refusal must name {named:?}, got {message:?}"
                );
            }
            // The refusal is about a member of a nested structure, not about a
            // pair of the request's own parameters, so neither structured
            // parameter list is filled in.
            for list in ["RequiredParameters", "MutuallyExclusiveParameters"] {
                let reported = at(&answer.body, &format!("/{list}"));
                assert_eq!(
                    reported,
                    Value::Null,
                    "case {case:?}: {list} must be absent, got {reported:?}"
                );
            }
        }
    }
}

/// The schedule a row drives: a supported interval-form creation rule carrying
/// the row's script set, and count-based retention.
fn schedule_for(row: &ScriptCase) -> Value {
    json!({
        "Name": SUBJECT_SCHEDULE,
        "CreateRule": {
            "Interval": 12,
            "IntervalUnit": "HOURS",
            "Scripts": [row.script.clone()],
        },
        "RetainRule": {"Count": 2},
    })
}

/// A policy holding a configuration the service accepts, for the update rows to
/// patch.
async fn subject(router: &MultiServiceRouter) -> String {
    let created = create(
        router,
        create_request(
            "script stage parameters subject",
            instance_snapshot_details(vec![good_schedule("daily")]),
        ),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the subject policy must be created, got {} with {:?}",
        created.status, created.body
    );
    created.policy_id()
}

/// Run every row against the create (as the only schedule and as the second of
/// two) and against the update, asserting a refused request stores and changes
/// nothing and an accepted one is read back carrying the script set it stated.
async fn assert_script_cases(rows: Vec<ScriptCase>) {
    let router = emulator();
    let subject_id = subject(&router).await;

    for row in rows {
        for position in [1usize, 2] {
            let mut schedules = Vec::new();
            if position == 2 {
                schedules.push(good_schedule("leading"));
            }
            schedules.push(schedule_for(&row));
            let details = instance_snapshot_details(schedules);
            let stated = row.script.clone();

            let case = format!("{} (as schedule {position} of a create)", row.case);
            let before = policy_count(&router).await;
            let answer = create(&router, create_request(&case, details.clone())).await;
            assert_owed(&case, &answer, &row.owed);
            match row.owed {
                Owed::Accepted => {
                    assert_eq!(
                        policy_count(&router).await,
                        before + 1,
                        "case {case:?}: an accepted create must store its policy"
                    );
                    let stored = at(
                        get(&router, &answer.policy_id()).await.policy(),
                        &format!(
                            "/PolicyDetails/Schedules/{}/CreateRule/Scripts/0",
                            position - 1
                        ),
                    );
                    assert!(
                        carries(&stored, &stated),
                        "case {case:?}: the stored script set must carry what it stated \
                         ({stated:?}), got {stored:?}"
                    );
                }
                Owed::Refused { .. } => assert_eq!(
                    policy_count(&router).await,
                    before,
                    "case {case:?}: a refused create must store no policy"
                ),
            }

            // The update runs the same walk, so it owes the same answer, and a
            // refused one leaves the stored configuration exactly as it was.
            let stored_before = at(get(&router, &subject_id).await.policy(), "/PolicyDetails");
            let case = format!("{} (as schedule {position} of an update)", row.case);
            let answer = update(&router, &subject_id, json!({"PolicyDetails": details})).await;
            assert_owed(&case, &answer, &row.owed);
            let read = at(get(&router, &subject_id).await.policy(), "/PolicyDetails");
            match row.owed {
                Owed::Accepted => {
                    let stored = at(
                        &read,
                        &format!("/Schedules/{}/CreateRule/Scripts/0", position - 1),
                    );
                    assert!(
                        carries(&stored, &stated),
                        "case {case:?}: an accepted update must store what it stated \
                         ({stated:?}), got {stored:?}"
                    );
                    // Leave the subject holding the accepted configuration
                    // again, so the next row compares against a known state.
                    let restored = update(
                        &router,
                        &subject_id,
                        json!({
                            "PolicyDetails":
                                instance_snapshot_details(vec![good_schedule("daily")])
                        }),
                    )
                    .await;
                    assert_eq!(
                        restored.status, 200,
                        "case {case:?}: the subject policy must be restored, got {} with {:?}",
                        restored.status, restored.body
                    );
                }
                Owed::Refused { .. } => assert_eq!(
                    read, stored_before,
                    "case {case:?}: a refused update must leave the stored configuration alone"
                ),
            }
        }
    }
}

/// RULE: a script set that runs a POST script only may not state the parameter
/// that says what to do when the pre script fails, and one that runs a pre script
/// may — whichever way it says so.
///
/// The rows walk every set of stages a request can state (`StagesList` is
/// `@length(min: 1, max: 2)` over the two `StageValues` members, with no
/// `@uniqueItems`, so `PRE`, `POST`, both in either order and either repeated are
/// all of them) and the member omitted, each with the bounded parameter stated
/// `true`, stated `false` and omitted.
#[tokio::test]
async fn the_pre_script_parameter_follows_the_stages_the_set_runs() {
    // Each stated `Stages` value and whether the set it names runs a pre script
    // — which is every set naming `PRE`, plus the omitted member, whose
    // documented default is "PRE and POST".
    let stage_sets: [(&str, Option<Vec<&str>>, bool); 7] = [
        ("a pre script only", Some(vec![PRE_STAGE]), true),
        ("a post script only", Some(vec![POST_STAGE]), false),
        ("both scripts", Some(vec![PRE_STAGE, POST_STAGE]), true),
        (
            "both scripts, post first",
            Some(vec![POST_STAGE, PRE_STAGE]),
            true,
        ),
        (
            "the pre script twice",
            Some(vec![PRE_STAGE, PRE_STAGE]),
            true,
        ),
        (
            "the post script twice",
            Some(vec![POST_STAGE, POST_STAGE]),
            false,
        ),
        ("the documented default", None, true),
    ];

    let mut rows = Vec::new();
    for (stages, stated_stages, runs_a_pre_script) in stage_sets {
        for stated in [true, false] {
            rows.push(ScriptCase {
                case: format!("{stages} with {BOUNDED_PARAMETER} {stated}"),
                script: script(
                    stated_stages.clone(),
                    json!({ BOUNDED_PARAMETER: stated }),
                ),
                owed: if runs_a_pre_script {
                    Owed::Accepted
                } else {
                    Owed::Refused { stated }
                },
            });
        }
        // Omitting the parameter is what the sentence asks of a
        // post-script-only set, and is no fault for any other set either.
        rows.push(ScriptCase {
            case: format!("{stages} with {BOUNDED_PARAMETER} omitted"),
            script: script(stated_stages, json!({})),
            owed: Owed::Accepted,
        });
    }
    assert_script_cases(rows).await;
}

/// The sentence bounds ONE parameter of the structure: the sibling members whose
/// own documentation keys on no stage — `ExecutionTimeout` ("The timeout period
/// applies to the pre and post scripts individually") and `MaximumRetryCount`
/// ("the number of times Amazon Data Lifecycle Manager should retry scripts that
/// fail"), from `smithy_query(query="shape", shape="Script")` — are accepted
/// beside a post-script-only set, each at a bound of its own `@range` and in the
/// middle of it.
#[tokio::test]
async fn the_sibling_script_parameters_are_not_bounded_by_the_stages() {
    let mut rows = Vec::new();
    // `ExecutionTimeout` is `@range(min: 10, max: 300)` and `MaximumRetryCount`
    // `@range(min: 0, max: 3)` (`smithy_query(query="shape", shape="Script")`).
    for (timeout, retries) in [(10, 0), (60, 1), (300, 3)] {
        rows.push(ScriptCase {
            case: format!(
                "a post script only with ExecutionTimeout {timeout} and MaximumRetryCount \
                 {retries}"
            ),
            script: script(
                Some(vec![POST_STAGE]),
                json!({"ExecutionTimeout": timeout, "MaximumRetryCount": retries}),
            ),
            owed: Owed::Accepted,
        });
    }
    assert_script_cases(rows).await;
}

/// WHICH policies may carry a script set at all is the other sentence —
/// `CreateRule$Scripts` is "[Custom snapshot policies that target instances
/// only]" — and it is asked first: a policy that may not state `Scripts` is
/// refused for `Scripts`, the parameter the caller has to remove, and not for a
/// member nested inside it.
#[tokio::test]
async fn a_policy_that_may_not_carry_a_script_set_is_refused_for_the_set_itself() {
    let router = emulator();
    let mut details = instance_snapshot_details(vec![json!({
        "Name": SUBJECT_SCHEDULE,
        "CreateRule": {
            "Interval": 12,
            "IntervalUnit": "HOURS",
            "Scripts": [script(Some(vec![POST_STAGE]), json!({ BOUNDED_PARAMETER: true }))],
        },
        "RetainRule": {"Count": 2},
    })]);
    // The same script set on a policy that targets VOLUME, which the member's
    // own documentation does not admit it for.
    details["ResourceTypes"] = json!(["VOLUME"]);

    let answer = create(
        &router,
        create_request("a volume policy carrying a script set", details),
    )
    .await;
    let case = "a post-script-only set on a volume-targeting policy";
    assert_eq!(
        answer.status, INVALID_REQUEST_STATUS,
        "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with {:?}",
        answer.status, answer.body
    );
    let message = answer.message();
    assert!(
        message.contains("Scripts") && !message.contains(BOUNDED_PARAMETER),
        "case {case:?}: the set itself must be what is refused, got {message:?}"
    );
    assert_eq!(
        policy_count(&router).await,
        0,
        "case {case:?}: a refused create must store no policy"
    );
}
