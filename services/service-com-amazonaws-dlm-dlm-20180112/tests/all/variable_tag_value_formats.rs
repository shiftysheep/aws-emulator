// SPDX-License-Identifier: CC0-1.0

//! The values a schedule's variable tags may carry, end to end over HTTP.
//!
//! The rule under test: Amazon Data Lifecycle Manager refuses a create or an
//! update whose schedule states a variable tag outside the value set the member
//! enumerates — "Values must be in one of the two following formats:
//! `$(instance-id)` or `$(timestamp)`" (`smithy_query(query="doc",
//! shape="Schedule", member="VariableTags")`) — with `InvalidRequestException`
//! (HTTP 400, `Code` `InvalidParameter`) and before any policy is stored or
//! changed, and accepts and reports back a tag carrying either of the two values.
//! It is the same kind of sentence as the sibling member's "The supported values
//! are 1, 2, 3, 4, 6, 8, 12, and 24", which `interval_validation.rs` drives.
//!
//! The model cannot express the set: `Tag$Value` targets `String` with
//! `@length(0, 500)` and `@pattern("^[\p{all}]*$")` (`smithy_query(query="shape",
//! shape="Tag")`), so every value below is one the constraint walk admits and
//! only the documented rule refuses.
//!
//! The table spans the class rather than the one request the issue cited: both
//! admitted values and several near misses (case, spelling, punctuation,
//! surrounding whitespace, concatenation, an undocumented placeholder, free
//! text, the empty value and a value at the member's modelled maximum length),
//! every element of a multi-tag list, every element of `Schedules`, the policy
//! types that admit the member, and both write paths.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests are signed for.
const REGION: &str = "us-east-2";

/// The modelled client error this service answers for a refused parameter, its
/// `@httpError` status and its `Code`.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// The two values a variable tag may carry, verbatim from the member's
/// documentation.
const ADMITTED_VARIABLE_TAG_VALUES: [&str; 2] = ["$(instance-id)", "$(timestamp)"];

/// The longest value `Tag$Value` admits at all (`@length(0, 500)`), so a value of
/// that length reaches the documented rule rather than the constraint walk.
const TAG_VALUE_MAX_LENGTH: usize = 500;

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
    let answer = call(router, "GET", "/policies", None).await;
    answer.body["Policies"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// Assert `answer` is this service's modelled refusal, naming `member`, the
/// `schedule` that carries the fault and the `value` it refused.
fn assert_refused(case: &str, member: &str, schedule: &str, value: &str, answer: &Answer) {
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
        answer.body
    );
    assert!(
        answer.message().contains(member),
        "case {case:?}: the refusal must name {member:?}, got {:?}",
        answer.message()
    );
    assert!(
        answer.message().contains(schedule),
        "case {case:?}: the refusal must name the schedule {schedule:?}, got {:?}",
        answer.message()
    );
    assert!(
        answer.message().contains(value),
        "case {case:?}: the refusal must name the value it refused, got {:?}",
        answer.message()
    );
    for admitted in ADMITTED_VARIABLE_TAG_VALUES {
        assert!(
            answer.message().contains(admitted),
            "case {case:?}: the refusal must publish the admitted format {admitted:?}, got {:?}",
            answer.message()
        );
    }
}

/// A custom snapshot policy that targets instances — the target
/// `Schedule$VariableTags` is admitted for — whose schedules are `schedules`.
fn instance_details(schedules: Value) -> Value {
    json!({
        "PolicyType": "EBS_SNAPSHOT_MANAGEMENT",
        "ResourceTypes": ["INSTANCE"],
        "TargetTags": [{"Key": "backup", "Value": "daily"}],
        "Schedules": schedules,
    })
}

/// A custom AMI policy, the other kind the member's sentence names ("[AMI
/// policies and snapshot policies that target instances only]").
fn image_details(schedules: Value) -> Value {
    json!({
        "PolicyType": "IMAGE_MANAGEMENT",
        "ResourceTypes": ["INSTANCE"],
        "TargetTags": [{"Key": "backup", "Value": "weekly"}],
        "Schedules": schedules,
    })
}

/// One schedule named `name`, carrying `variable_tags` when stated.
fn schedule(name: Option<&str>, variable_tags: Option<Value>) -> Value {
    let mut schedule = json!({
        "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"},
        "RetainRule": {"Count": 7},
    });
    if let Some(name) = name {
        schedule["Name"] = json!(name);
    }
    if let Some(variable_tags) = variable_tags {
        schedule["VariableTags"] = variable_tags;
    }
    schedule
}

/// A create request carrying `details`.
fn create_request(details: Value) -> Value {
    json!({
        "ExecutionRoleArn": role_arn(),
        "Description": "a schedule variable tags",
        "State": "ENABLED",
        "PolicyDetails": details,
    })
}

/// A variable tag list carrying the one `value` under test.
fn one_tag(value: &str) -> Value {
    json!([{"Key": "tracker", "Value": value}])
}

/// Every value a variable tag may carry, as a list a schedule can state: each
/// admitted value alone, both of them together, the same value on several keys,
/// and the empty list the member's `@length(min: 0)` admits.
fn admitted_lists() -> Vec<(String, Value)> {
    let mut lists: Vec<(String, Value)> = ADMITTED_VARIABLE_TAG_VALUES
        .iter()
        .map(|value| (format!("the admitted value {value}"), one_tag(value)))
        .collect();
    lists.push((
        "both admitted values, one per key".to_string(),
        json!([
            {"Key": "instance", "Value": ADMITTED_VARIABLE_TAG_VALUES[0]},
            {"Key": "taken-at", "Value": ADMITTED_VARIABLE_TAG_VALUES[1]},
        ]),
    ));
    lists.push((
        "one admitted value on two keys".to_string(),
        json!([
            {"Key": "tracker", "Value": ADMITTED_VARIABLE_TAG_VALUES[1]},
            {"Key": "second-tracker", "Value": ADMITTED_VARIABLE_TAG_VALUES[1]},
        ]),
    ));
    lists.push(("an empty variable tag list".to_string(), json!([])));
    lists
}

/// Values the member's two formats do NOT admit: near misses in case, spelling,
/// punctuation, surrounding whitespace and concatenation, an undocumented
/// placeholder, free text, the empty value, and a value at the member's modelled
/// maximum length.
fn refused_values() -> Vec<String> {
    let mut values: Vec<String> = [
        // The request the issue recorded.
        "not-a-variable",
        "$(INSTANCE-ID)",
        "$(Timestamp)",
        "$(instance_id)",
        "$(instanceid)",
        "$(instance-id",
        "instance-id",
        "$instance-id",
        "${instance-id}",
        "$(instance-id) ",
        " $(timestamp)",
        "$(instance-id)$(timestamp)",
        "$(instance-id)-backup",
        // A placeholder the member does not document.
        "$(volume-id)",
        "",
        "daily",
    ]
    .iter()
    .map(|value| (*value).to_string())
    .collect();
    values.push("v".repeat(TAG_VALUE_MAX_LENGTH));
    values
}

/// A variable tag carrying one of the two documented values is accepted by both
/// write paths, on every policy type the member's sentence names, and is reported
/// back by a read.
#[tokio::test]
async fn a_variable_tag_carrying_a_documented_value_is_accepted_and_read_back() {
    let router = emulator();

    for (what, variable_tags) in admitted_lists() {
        for (policy_type, details) in [
            ("a snapshot policy targeting instances", instance_details as fn(Value) -> Value),
            ("an AMI policy", image_details as fn(Value) -> Value),
        ] {
            let case = format!("{what} on {policy_type}");
            let schedules = json!([schedule(Some("daily"), Some(variable_tags.clone()))]);
            let created = create(&router, create_request(details(schedules))).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: expected HTTP 200, got {} with {:?}",
                created.status, created.body
            );

            // Round trip: the accepted tags are what the stored policy reports.
            let id = created.policy_id();
            let read = get(&router, &id).await;
            assert_eq!(
                at(read.policy(), "/PolicyDetails/Schedules/0/VariableTags"),
                variable_tags,
                "case {case:?}: expected the schedule to report {variable_tags:?}, got {:?}",
                at(read.policy(), "/PolicyDetails/Schedules/0/VariableTags")
            );

            // And the same list through the other write path, read back from the
            // policy the update replaced the configuration of.
            let replacement = json!([schedule(Some("patched"), Some(variable_tags.clone()))]);
            let patched = update(
                &router,
                &id,
                json!({"PolicyDetails": details(replacement)}),
            )
            .await;
            assert_eq!(
                patched.status, 200,
                "case {case:?}: expected HTTP 200 from the update, got {} with {:?}",
                patched.status, patched.body
            );
            let read = get(&router, &id).await;
            assert_eq!(
                at(read.policy(), "/PolicyDetails/Schedules/0/VariableTags"),
                variable_tags,
                "case {case:?}: expected the updated schedule to report {variable_tags:?}, got {:?}",
                at(read.policy(), "/PolicyDetails/Schedules/0/VariableTags")
            );
        }
    }
}

/// A variable tag carrying anything else is refused by both write paths, and the
/// refusal names the element, the schedule and the value — whichever element of
/// the list and whichever element of `Schedules` carries it. Nothing is stored or
/// changed.
#[tokio::test]
async fn a_variable_tag_value_outside_the_documented_formats_is_refused() {
    let router = emulator();

    // The subject of the update rows: a policy whose stored schedule carries a
    // variable tag the service accepts.
    let accepted = one_tag(ADMITTED_VARIABLE_TAG_VALUES[0]);
    let subject = create(
        &router,
        create_request(instance_details(json!([schedule(
            Some("daily"),
            Some(accepted.clone())
        )]))),
    )
    .await;
    assert_eq!(
        subject.status, 200,
        "the subject policy must be created, got {} with {:?}",
        subject.status, subject.body
    );
    let subject_id = subject.policy_id();
    let stored_schedules = at(
        get(&router, &subject_id).await.policy(),
        "/PolicyDetails/Schedules",
    );

    for value in refused_values() {
        // The element of the list that carries the fault, the schedule that
        // carries that list, and how a refusal names each of them: the first tag
        // of the only schedule, the SECOND tag of that list, and the first tag of
        // the SECOND, unnamed schedule — which a refusal names by its position.
        let rows: Vec<(&str, Value, &str, &str)> = vec![
            (
                "the only variable tag of the only schedule",
                json!([schedule(Some("daily"), Some(one_tag(&value)))]),
                "VariableTags[1]",
                "daily",
            ),
            (
                "the second variable tag of the only schedule",
                json!([schedule(
                    Some("daily"),
                    Some(json!([
                        {"Key": "instance", "Value": ADMITTED_VARIABLE_TAG_VALUES[0]},
                        {"Key": "tracker", "Value": value},
                    ]))
                )]),
                "VariableTags[2]",
                "daily",
            ),
            (
                "the variable tag of the second, unnamed schedule",
                json!([
                    schedule(None, Some(accepted.clone())),
                    schedule(None, Some(one_tag(&value))),
                ]),
                "VariableTags[1]",
                "Schedules[2]",
            ),
        ];

        for (where_stated, schedules, named_member, named_schedule) in rows {
            let case = format!("the value {value:?} on {where_stated}");
            let before = policy_count(&router).await;
            let answer = create(&router, create_request(instance_details(schedules.clone()))).await;
            assert_refused(&case, named_member, named_schedule, &value, &answer);
            assert_eq!(
                policy_count(&router).await,
                before,
                "case {case:?}: a refused create must leave no policy behind"
            );

            let case = format!("{case}, through an update");
            let answer = update(
                &router,
                &subject_id,
                json!({"PolicyDetails": instance_details(schedules)}),
            )
            .await;
            assert_refused(&case, named_member, named_schedule, &value, &answer);
            assert_eq!(
                at(
                    get(&router, &subject_id).await.policy(),
                    "/PolicyDetails/Schedules"
                ),
                stored_schedules,
                "case {case:?}: a refused update must leave the stored schedules alone"
            );
        }
    }
}
