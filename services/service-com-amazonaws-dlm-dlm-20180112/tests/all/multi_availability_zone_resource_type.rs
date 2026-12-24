// SPDX-License-Identifier: CC0-1.0

//! The resource type a policy HOLDS, end to end over HTTP.
//!
//! The rule under test: a configuration member belongs to exactly the kinds of
//! policy its OWN `[... only]` sentences name, and where one of those sentences
//! fixes the member's value for a kind of policy, a policy of that kind holds
//! that value — every read reports it, a replacement configuration restating it
//! asks for no change, and one naming another value is refused.
//!
//! `PolicyDetails$ResourceType` carries two such sentences
//! (`smithy_query(query="doc", shape="PolicyDetails", member="ResourceType")`):
//!
//! * "[Default policies only] Specify the type of default policy to create",
//!   with `VOLUME` for the EBS-snapshot kind and `INSTANCE` for the EBS-backed
//!   AMI kind, so a DEFAULT policy holds the kind its create stated;
//! * "[MultiAvailabilityZone policies only] For MultiAvailabilityZone policies,
//!   this value is always `VOLUME`", so a policy of that class holds `VOLUME`,
//!   fixed by the class rather than stated by a request.
//!
//! A custom policy of no class is named by neither sentence: it states what it
//! targets as `ResourceTypes` instead, holds no resource type and may state the
//! member nowhere.
//!
//! `UpdateLifecyclePolicyRequest$PolicyDetails` is where an update states the
//! member — "The configuration of the lifecycle policy. You cannot update the
//! policy type or the resource type", a sentence that rules out CHANGING it and
//! excludes the structure for no class.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the
//! same path a client takes.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// An `ExecutionRoleArn` satisfying `^arn:aws(-[a-z]{1,4}){0,2}:iam::\d+:role/`
/// in the emulator's own account, so `iam:PassRole` is granted.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AWSDataLifecycleManagerDefaultRole";

/// The region every case is signed for. One emulator per case, so no case shares
/// a region's stored policies — or the count the policy class publishes — with
/// another.
const REGION: &str = "us-east-1";

/// The one `PolicyClassValues` member (`smithy_query(query="shape",
/// shape="PolicyClassValues")`).
const MULTI_AVAILABILITY_ZONE_POLICY: &str = "MULTI_AVAILABILITY_ZONE_POLICY";

/// Every `ResourceTypeValues` member — the whole catalog of resource types a
/// configuration can name (`smithy_query(query="shape",
/// shape="ResourceTypeValues")`, whose values are `VOLUME` and `INSTANCE`;
/// `DefaultPolicyTypeValues` spells the same two).
const RESOURCE_TYPE_VALUES: [&str; 2] = ["VOLUME", "INSTANCE"];

/// The value `PolicyDetails$ResourceType`'s `[MultiAvailabilityZone policies
/// only]` paragraph fixes for a policy of that class: "this value is always
/// `VOLUME`".
const CLASS_RESOURCE_TYPE: &str = "VOLUME";

/// `PolicyDetails$PolicyLanguage`: "`SIMPLIFIED` To create a default or
/// MultiAvailabilityZone policy."
const SIMPLIFIED: &str = "SIMPLIFIED";

/// The modelled refusal, its `@httpError` status and its `Code`.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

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
    /// The `LifecyclePolicy` a `GetLifecyclePolicy` reported.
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

    /// The refusal's `Message`, or the empty string.
    fn message(&self) -> &str {
        self.body["Message"].as_str().unwrap_or_default()
    }
}

/// A SigV4 credential scope naming this service in `REGION` — what makes a call
/// a call to that region's endpoint.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/dlm/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("dlm.{REGION}.amazonaws.com"))
        .header("authorization", authorization());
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

async fn patch(router: &MultiServiceRouter, id: &str, request: Value) -> Answer {
    call(router, "PATCH", &format!("/policies/{id}"), Some(request)).await
}

async fn get(router: &MultiServiceRouter, id: &str) -> Answer {
    call(router, "GET", &format!("/policies/{id}"), None).await
}

/// Whether `GetLifecyclePolicies?resourceTypes=<resource_type>` selects `id`.
async fn listed_under(
    router: &MultiServiceRouter,
    case: &str,
    resource_type: &str,
    id: &str,
) -> bool {
    let answer = call(
        router,
        "GET",
        &format!("/policies?resourceTypes={resource_type}"),
        None,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200 from GetLifecyclePolicies, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["Policies"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .any(|policy| policy["PolicyId"] == json!(id))
}

/// The value at `pointer`, or `Value::Null`.
fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// A create request carrying `extra` on top of the three members the model marks
/// `@required`. The description is spelled in the characters
/// `PolicyDescription`'s `@pattern(^[0-9A-Za-z _-]+$)` admits, so a case name is
/// never what gets refused.
fn create_request(description: &str, extra: Value) -> Value {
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
    let mut request = json!({
        "ExecutionRoleArn": ROLE_ARN,
        "Description": if spelled.is_empty() { "a policy".to_string() } else { spelled },
        "State": "ENABLED",
    });
    let body = request.as_object_mut().expect("the request is an object");
    for (name, value) in extra.as_object().expect("the extra members are an object") {
        body.insert(name.clone(), value.clone());
    }
    request
}

/// A custom EBS snapshot policy's configuration, targeting `target` as
/// `ResourceTypes` — the member a custom policy states its target in. The
/// creation interval stays inside `CreateRule$Interval`'s supported set.
fn custom_snapshot_details(target: &str) -> Value {
    json!({
        "PolicyType": "EBS_SNAPSHOT_MANAGEMENT",
        "ResourceTypes": [target],
        "TargetTags": [{"Key": "backup", "Value": "daily"}],
        "Schedules": [{
            "Name": "daily",
            "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"},
            "RetainRule": {"Count": 7},
        }],
    })
}

/// One stored policy, with the resource type its kind gives it.
struct Subject {
    /// What is particular about this row.
    case: &'static str,
    /// The create request that makes the policy, beside the `@required` members.
    create: Value,
    /// The `PolicyDetails$ResourceType` every read of it reports, or `None` for a
    /// kind of policy the member's sentences do not name.
    reported: Option<&'static str>,
    /// The resource type the `resourceTypes` filter selects it under — the one
    /// member of the catalog it is listed for.
    target: &'static str,
}

/// The table: every kind of policy the member's sentences name, and one they do
/// not.
fn subjects() -> Vec<Subject> {
    let mut subjects = vec![Subject {
        case: "a MultiAvailabilityZone policy",
        create: json!({"PolicyClass": MULTI_AVAILABILITY_ZONE_POLICY}),
        reported: Some(CLASS_RESOURCE_TYPE),
        target: CLASS_RESOURCE_TYPE,
    }];
    // Both kinds of default policy, from the catalog rather than from one cited
    // value.
    for kind in RESOURCE_TYPE_VALUES {
        subjects.push(Subject {
            case: match kind {
                "VOLUME" => "a default VOLUME policy",
                _ => "a default INSTANCE policy",
            },
            create: json!({"DefaultPolicy": kind}),
            reported: Some(kind),
            target: kind,
        });
    }
    subjects.push(Subject {
        case: "a custom snapshot policy, which the members sentences do not name",
        create: json!({"PolicyDetails": custom_snapshot_details("INSTANCE")}),
        reported: None,
        target: "INSTANCE",
    });
    subjects
}

/// The replacement configuration for `subject` that restates `resource_type`,
/// plus `extra` — the rest of the configuration, which says nothing about the
/// resource type.
fn replacement(resource_type: Option<&str>, extra: &Value) -> Value {
    let mut details = json!({"PolicyLanguage": SIMPLIFIED});
    if let Some(resource_type) = resource_type {
        details["ResourceType"] = json!(resource_type);
    }
    for (member, value) in extra.as_object().expect("the extra members are an object") {
        details[member] = value.clone();
    }
    details
}

/// The rest of a replacement configuration, as rows: nothing, and each member of
/// the `[Default policies only]` set whose own sentence names the
/// MultiAvailabilityZone class beside the default policies, so every row is a
/// configuration both kinds of subject may state.
fn other_members() -> Vec<(&'static str, Value)> {
    vec![
        ("nothing else", json!({})),
        ("CopyTags true", json!({"CopyTags": true})),
        ("CopyTags false", json!({"CopyTags": false})),
        (
            "an exclusion",
            json!({"Exclusions": {"ExcludeTags": [{"Key": "skip", "Value": "never"}]}}),
        ),
    ]
}

/// RULE — a policy of every kind the member's sentences name reports the resource
/// type its kind gives it, and is selected by the `resourceTypes` filter under
/// that one type; a policy of a kind neither sentence names reports none.
///
/// The rows differ along what the rule generalises over: the kind of policy (the
/// class, both kinds of default policy, and a custom policy that holds no
/// resource type) and, for the filter, every member of the `ResourceTypeValues`
/// catalog.
#[tokio::test]
async fn every_policy_reports_the_resource_type_its_kind_gives_it() {
    for Subject {
        case,
        create: request,
        reported,
        target,
    } in subjects()
    {
        // One emulator per row: "You can create one MultiAvailabilityZone policy
        // per Region".
        let router = emulator();
        let created = create(&router, create_request(case, request)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the subject policy must be created, got {} with {:?}",
            created.status, created.body
        );
        let id = created.policy_id();

        let read = get(&router, &id).await;
        let expected = reported.map(|value| json!(value)).unwrap_or(Value::Null);
        assert_eq!(
            at(read.policy(), "/PolicyDetails/ResourceType"),
            expected,
            "case {case:?}: expected PolicyDetails.ResourceType to report {expected:?}, got {:?}",
            at(read.policy(), "/PolicyDetails/ResourceType")
        );

        for candidate in RESOURCE_TYPE_VALUES {
            let selects = listed_under(&router, case, candidate, &id).await;
            assert_eq!(
                selects,
                candidate == target,
                "case {case:?}: resourceTypes={candidate} must {}select the policy, got \
                 {selects:?}",
                if candidate == target { "" } else { "not " }
            );
        }
    }
}

/// RULE, on the update path — a replacement configuration restating the resource
/// type the policy holds asks for no change, so it is accepted and every later
/// read still reports that type, whatever else the configuration states.
///
/// The rows differ along what the rule generalises over: every kind of policy
/// that holds a resource type, and the rest of the configuration stated beside
/// the member.
#[tokio::test]
async fn an_update_restating_the_resource_type_the_policy_holds_is_accepted() {
    for Subject {
        case,
        create: request,
        reported,
        ..
    } in subjects()
    {
        let Some(held) = reported else {
            continue;
        };
        for (rest, extra) in other_members() {
            let case = format!("{case} restating ResourceType {held} with {rest}");
            let case = case.as_str();
            let router = emulator();
            let created = create(&router, create_request(case, request.clone())).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the subject policy must be created, got {} with {:?}",
                created.status, created.body
            );
            let id = created.policy_id();

            let details = replacement(Some(held), &extra);
            let updated = patch(&router, &id, json!({"PolicyDetails": details})).await;
            assert_eq!(
                updated.status, 200,
                "case {case:?}: expected HTTP 200 from the update, got {} with {:?}",
                updated.status, updated.body
            );

            let read = get(&router, &id).await;
            assert_eq!(
                at(read.policy(), "/PolicyDetails/ResourceType"),
                json!(held),
                "case {case:?}: expected PolicyDetails.ResourceType to report {held:?} after \
                 the update, got {:?}",
                at(read.policy(), "/PolicyDetails/ResourceType")
            );
            // And the rest of the configuration the replacement stated took
            // effect, so the member was admitted rather than the request refused
            // for it.
            for (member, value) in extra.as_object().expect("the extra members are an object") {
                let pointer = format!("/PolicyDetails/{member}");
                assert_eq!(
                    at(read.policy(), &pointer),
                    *value,
                    "case {case:?}: expected {pointer} to report {value:?}, got {:?}",
                    at(read.policy(), &pointer)
                );
            }
        }
    }
}

/// RULE, the refusal side — a replacement configuration naming a resource type
/// the policy does not hold asks for the change
/// `UpdateLifecyclePolicyRequest$PolicyDetails` rules out, so it is refused and
/// writes nothing.
///
/// The rows span every kind of policy that holds a resource type and every member
/// of the catalog other than the one it holds.
#[tokio::test]
async fn an_update_naming_another_resource_type_is_refused_and_writes_nothing() {
    for Subject {
        case,
        create: request,
        reported,
        ..
    } in subjects()
    {
        let Some(held) = reported else {
            continue;
        };
        for stated in RESOURCE_TYPE_VALUES.into_iter().filter(|value| *value != held) {
            let case = format!("{case} asked to hold {stated} instead of {held}");
            let case = case.as_str();
            let router = emulator();
            let created = create(&router, create_request(case, request.clone())).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the subject policy must be created, got {} with {:?}",
                created.status, created.body
            );
            let id = created.policy_id();
            let before = get(&router, &id).await;

            let details = replacement(Some(stated), &json!({}));
            let answer = patch(&router, &id, json!({"PolicyDetails": details})).await;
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
            let expected = "The following parameter(s) cannot be updated: ResourceType";
            assert_eq!(
                answer.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                answer.message()
            );

            let after = get(&router, &id).await;
            assert_eq!(
                after.policy(),
                before.policy(),
                "case {case:?}: a refused update must leave the stored policy exactly as it was"
            );
        }
    }
}

/// The same rule read through the OTHER spelling of a target: a policy of the
/// class holds `VOLUME`, so a replacement configuration moving it to the other
/// resource type is refused whichever member states it — `ResourceType`, the
/// member its class fixes, which may not be CHANGED, or `ResourceTypes`, the
/// member a CUSTOM policy alone names its target in, which a policy of the class
/// may not state at all — and the policy stays listed under the type it holds.
#[tokio::test]
async fn a_policy_of_the_class_cannot_be_moved_to_the_other_resource_type() {
    let other = RESOURCE_TYPE_VALUES
        .into_iter()
        .find(|value| *value != CLASS_RESOURCE_TYPE)
        .expect("the catalog holds a resource type besides the one the class fixes");
    let spellings: Vec<(&str, Value, String)> = vec![
        (
            "ResourceType",
            json!(other),
            "The following parameter(s) cannot be updated: ResourceType".to_string(),
        ),
        (
            "ResourceTypes",
            json!([other]),
            "The parameter PolicyDetails.ResourceTypes is supported for custom policies only."
                .to_string(),
        ),
    ];
    for (member, value, expected) in spellings {
        let case = format!("a MultiAvailabilityZone policy asked to target {other} as {member}");
        let case = case.as_str();
        let router = emulator();
        let created = create(
            &router,
            create_request(
                case,
                json!({"PolicyClass": MULTI_AVAILABILITY_ZONE_POLICY}),
            ),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the subject policy must be created, got {} with {:?}",
            created.status, created.body
        );
        let id = created.policy_id();
        let before = get(&router, &id).await;

        let mut details = replacement(None, &json!({}));
        details[member] = value;
        let answer = patch(&router, &id, json!({"PolicyDetails": details})).await;
        assert_eq!(
            answer.status, INVALID_REQUEST_STATUS,
            "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with {:?}",
            answer.status, answer.body
        );
        let expected = expected.as_str();
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
        let after = get(&router, &id).await;
        assert_eq!(
            after.policy(),
            before.policy(),
            "case {case:?}: a refused update must leave the stored policy exactly as it was"
        );
        assert!(
            listed_under(&router, case, CLASS_RESOURCE_TYPE, &id).await,
            "case {case:?}: the policy must still be listed under \
             resourceTypes={CLASS_RESOURCE_TYPE}"
        );
    }
}

/// The admission is no WIDER than the member's own sentences: a custom policy of
/// no class is named by neither of them, so it may state the member nowhere —
/// the refusal naming the parameter and the kind of policy it belongs to, and the
/// stored policy left as it was.
///
/// The rows span every member of the catalog, so no value is admitted by a rule
/// no case exercises.
#[tokio::test]
async fn a_policy_that_holds_no_resource_type_may_state_the_member_nowhere() {
    for stated in RESOURCE_TYPE_VALUES {
        let case = format!("a custom snapshot policy stating ResourceType {stated}");
        let case = case.as_str();
        let router = emulator();
        let created = create(
            &router,
            create_request(
                case,
                json!({"PolicyDetails": custom_snapshot_details("VOLUME")}),
            ),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the subject policy must be created, got {} with {:?}",
            created.status, created.body
        );
        let id = created.policy_id();
        let before = get(&router, &id).await;

        let mut details = custom_snapshot_details("VOLUME");
        details["ResourceType"] = json!(stated);
        let answer = patch(&router, &id, json!({"PolicyDetails": details})).await;
        assert_eq!(
            answer.status, INVALID_REQUEST_STATUS,
            "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with {:?}",
            answer.status, answer.body
        );
        let expected =
            "The parameter PolicyDetails.ResourceType is supported for default policies only.";
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
        let after = get(&router, &id).await;
        assert_eq!(
            after.policy(),
            before.policy(),
            "case {case:?}: a refused update must leave the stored policy exactly as it was"
        );
    }
}

/// RULE, as a round trip — the configuration a read reports for a policy of the
/// class is a configuration an update of that policy may state, so sending it
/// back is accepted and every member it carried is reported again unchanged.
///
/// The rows differ in what the policy was created with, which is what the
/// reported configuration then carries.
#[tokio::test]
async fn the_reported_configuration_of_a_policy_of_the_class_round_trips() {
    let rows: Vec<(&str, Value)> = vec![
        ("no parameters", json!({})),
        ("its copy-tags parameter", json!({"CopyTags": true})),
        (
            "its exclusions",
            json!({"Exclusions": {"ExcludeBootVolumes": true}}),
        ),
    ];
    for (rest, stated) in rows {
        let case = format!("a MultiAvailabilityZone policy created with {rest}");
        let case = case.as_str();
        let router = emulator();
        let mut request = json!({"PolicyClass": MULTI_AVAILABILITY_ZONE_POLICY});
        for (member, value) in stated.as_object().expect("the stated members are an object") {
            request[member] = value.clone();
        }
        let created = create(&router, create_request(case, request)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the subject policy must be created, got {} with {:?}",
            created.status, created.body
        );
        let id = created.policy_id();

        let reported = at(get(&router, &id).await.policy(), "/PolicyDetails");
        assert_eq!(
            at(&reported, "/ResourceType"),
            json!(CLASS_RESOURCE_TYPE),
            "case {case:?}: the reported configuration must carry the resource type the class \
             fixes, got {:?}",
            at(&reported, "/ResourceType")
        );

        let updated = patch(&router, &id, json!({"PolicyDetails": reported.clone()})).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: the reported configuration must be accepted back, got {} with {:?}",
            updated.status, updated.body
        );

        let after = at(get(&router, &id).await.policy(), "/PolicyDetails");
        for (member, value) in reported
            .as_object()
            .expect("the reported configuration is an object")
        {
            assert_eq!(
                at(&after, &format!("/{member}")),
                *value,
                "case {case:?}: expected {member} to report {value:?} after the round trip, got \
                 {:?}",
                at(&after, &format!("/{member}"))
            );
        }
    }
}
