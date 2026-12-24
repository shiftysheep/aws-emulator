// SPDX-License-Identifier: CC0-1.0

//! What an update does with a configuration member the model documents for a
//! kind of CUSTOM policy only when the policy it addresses is NOT a custom
//! policy, end to end over HTTP.
//!
//! The rule under test, the mirror image of the `[Default policies only]` rule
//! and the same one `custom_policy_only_parameters.rs` pins for a DEFAULT policy:
//! a `PolicyDetails` member the documentation gives to one kind of policy is
//! accepted only by a request for a policy of that kind, so a request creating or
//! updating a policy of ANY other kind that states a member a custom policy alone
//! is configured from is refused with `InvalidRequestException` (HTTP 400, `Code`
//! `InvalidParameter`) and writes nothing. A policy carrying the
//! MultiAvailabilityZone class is such a policy: it is no custom policy
//! (`PolicyDetails$PolicyLanguage`: "`SIMPLIFIED` To create a default or
//! MultiAvailabilityZone policy. `STANDARD` To create a custom policy", and
//! `LifecyclePolicy$DefaultPolicy` reports `false` for a custom policy and for one
//! of this class alike), so a replacement configuration may state none of those
//! members for it, and no update can leave it holding a configuration no create of
//! one could ever have produced.
//!
//! Which members those are, from `smithy_query(query="shape",
//! shape="PolicyDetails")`: `ResourceTypes` ("[Custom snapshot policies only]"),
//! `ResourceLocations`, `TargetTags`, `Schedules` and `Parameters` ("[Custom
//! snapshot and AMI policies only]"), `EventSource` and `Actions` ("[Event-based
//! policies only]").
//!
//! Every case drives the router, so each one exercises routing, deserialization,
//! the handler, the persisted record and serialization — the path a client takes.
//! The rows span the whole member set and differ along what the rule generalises
//! over: which member, the value's type (a list, a structure, a list of
//! structures), the value itself, and how many of the members one request states.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests are signed for.
const REGION: &str = "eu-central-1";

/// A destination Region for the event-based policy's copy action, matching
/// `TargetRegion`'s `^([a-z]+-){2,3}\d$`.
const OTHER_REGION: &str = "us-west-2";

/// The only value `PolicyClassValues` admits (`smithy_query(query="shape",
/// shape="PolicyClassValues")`), the class that "Creates a MultiAvailabilityZone
/// policy".
const MULTI_AVAILABILITY_ZONE_POLICY: &str = "MULTI_AVAILABILITY_ZONE_POLICY";

/// The `PolicyLanguage` a policy of that class is configured in.
const SIMPLIFIED: &str = "SIMPLIFIED";

/// The resource type `PolicyDetails$ResourceType` fixes for a policy of the class:
/// "[MultiAvailabilityZone policies only] For MultiAvailabilityZone policies, this
/// value is always `VOLUME`".
const CLASS_TARGET: &str = "VOLUME";

/// The modelled client error this service answers for a refused parameter, its
/// `@httpError` status and its `Code`.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// An `ExecutionRoleArn` satisfying `^arn:aws(-[a-z]{1,3}){0,2}:iam::\d+:role/`
/// in the emulator's own account, so `iam:PassRole` is granted.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/AWSDataLifecycleManagerDefaultRole",
        engine::emulator_account_id()
    )
}

/// One emulator: a router carrying only this service, over one shared engine.
///
/// One per case, because "You can create one MultiAvailabilityZone policy per
/// Region" (`smithy_query(query="doc", shape="CreateLifecyclePolicyRequest",
/// member="PolicyClass")`), so each case gets a store of its own.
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
        self.body["Message"].as_str().unwrap_or_default()
    }

    /// The ids `GetLifecyclePolicies` reported, in the order it listed them.
    fn listed_ids(&self) -> Vec<String> {
        self.body["Policies"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .map(|policy| policy["PolicyId"].as_str().unwrap_or_default().to_string())
            .collect()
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

/// A create that must be accepted, answering the new policy's id.
async fn create_ok(router: &MultiServiceRouter, case: &str, request: Value) -> String {
    let answer = call(router, "POST", "/policies", Some(request)).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200 from CreateLifecyclePolicy, got {} with {:?}",
        answer.status, answer.body
    );
    answer.policy_id()
}

async fn get(router: &MultiServiceRouter, case: &str, id: &str) -> Answer {
    let answer = call(router, "GET", &format!("/policies/{id}"), None).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200 from GetLifecyclePolicy, got {} with {:?}",
        answer.status, answer.body
    );
    answer
}

async fn update(router: &MultiServiceRouter, id: &str, request: Value) -> Answer {
    call(router, "PATCH", &format!("/policies/{id}"), Some(request)).await
}

fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// A create of a policy of the class: such a create "specif[ies] the request
/// parameters in the request body. You can't use the PolicyDetails request
/// structure", so it carries no configuration structure at all.
fn class_create(description: &str) -> Value {
    json!({
        "ExecutionRoleArn": role_arn(),
        "Description": description,
        "State": "ENABLED",
        "PolicyClass": MULTI_AVAILABILITY_ZONE_POLICY,
    })
}

/// A complete custom snapshot policy configuration targeting volumes — the kind of
/// policy the snapshot and AMI members belong to.
fn custom_snapshot_details() -> Value {
    json!({
        "PolicyType": "EBS_SNAPSHOT_MANAGEMENT",
        "ResourceTypes": [CLASS_TARGET],
        "TargetTags": [{"Key": "backup", "Value": "daily"}],
        "Schedules": [{
            "Name": "daily",
            "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"},
            "RetainRule": {"Count": 7},
        }],
    })
}

/// The same configuration targeting instances, which is the policy the `[Custom
/// snapshot policies that target instances only]` optional parameters belong to.
fn custom_instance_snapshot_details() -> Value {
    let mut details = custom_snapshot_details();
    details["ResourceTypes"] = json!(["INSTANCE"]);
    details
}

/// A complete event-based policy configuration — the kind the event members
/// belong to.
fn event_based_details() -> Value {
    json!({
        "PolicyType": "EVENT_BASED_POLICY",
        "EventSource": {
            "Type": "MANAGED_CWE",
            "Parameters": {
                "EventType": "shareSnapshot",
                "SnapshotOwner": ["000000000000"],
                "DescriptionRegex": "^share-.*$",
            },
        },
        "Actions": [{
            "Name": "copy",
            "CrossRegionCopy": [{
                "Target": OTHER_REGION,
                "EncryptionConfiguration": {"Encrypted": false},
                "RetainRule": {"Interval": 1, "IntervalUnit": "DAYS"},
            }],
        }],
    })
}

/// One configuration member a CUSTOM policy alone is configured from, with a value
/// for it and the kind of custom policy it belongs to.
struct Member {
    /// The case name: the member plus what is particular about this value.
    case: &'static str,
    /// The member's wire name inside `PolicyDetails`.
    member: &'static str,
    /// The value a request states for it.
    value: Value,
    /// A complete configuration of the kind of CUSTOM policy that does take this
    /// member, which the accepted side states the value inside.
    custom_details: fn() -> Value,
}

/// Every `PolicyDetails` member the model documents for a kind of custom policy
/// only, each with a value its target shape admits.
///
/// Source: `smithy_query(query="shape", shape="PolicyDetails")` — `ResourceTypes`
/// opens "[Custom snapshot policies only]", `ResourceLocations`, `TargetTags`,
/// `Schedules` and `Parameters` open "[Custom snapshot and AMI policies only]",
/// and `EventSource` and `Actions` open "[Event-based policies only]".
/// `ResourceTypeValuesList` and `ResourceLocationList` are both
/// `@length(min: 1, max: 1)`, so each states one element.
fn custom_policy_only_members() -> Vec<Member> {
    vec![
        Member {
            // The value the class itself fixes as the policy's target, so the
            // refusal is about the MEMBER and not about the value disagreeing
            // with what the policy holds.
            case: "ResourceTypes restating the target the class fixes",
            member: "ResourceTypes",
            value: json!([CLASS_TARGET]),
            custom_details: custom_snapshot_details,
        },
        Member {
            case: "ResourceTypes targeting INSTANCE",
            member: "ResourceTypes",
            value: json!(["INSTANCE"]),
            custom_details: custom_snapshot_details,
        },
        Member {
            case: "ResourceLocations in the Region",
            member: "ResourceLocations",
            value: json!(["CLOUD"]),
            custom_details: custom_snapshot_details,
        },
        Member {
            case: "ResourceLocations on an Outpost",
            member: "ResourceLocations",
            value: json!(["OUTPOST"]),
            custom_details: custom_snapshot_details,
        },
        Member {
            case: "TargetTags",
            member: "TargetTags",
            value: json!([{"Key": "backup", "Value": "daily"}]),
            custom_details: custom_snapshot_details,
        },
        Member {
            case: "Schedules",
            member: "Schedules",
            value: json!([{
                "Name": "daily",
                "CreateRule": {"Interval": 12, "IntervalUnit": "HOURS"},
                "RetainRule": {"Count": 7},
            }]),
            custom_details: custom_snapshot_details,
        },
        Member {
            case: "Parameters excluding the boot volume",
            member: "Parameters",
            value: json!({"ExcludeBootVolume": true}),
            // `ExcludeBootVolume` is "[Custom snapshot policies that target
            // instances only]", so the custom policy that takes it targets
            // instances.
            custom_details: custom_instance_snapshot_details,
        },
        Member {
            case: "EventSource",
            member: "EventSource",
            value: event_based_details()["EventSource"].clone(),
            custom_details: event_based_details,
        },
        Member {
            case: "Actions",
            member: "Actions",
            value: event_based_details()["Actions"].clone(),
            custom_details: event_based_details,
        },
    ]
}

/// `details` with `member` stated inside it.
fn stating(details: &Value, member: &str, value: &Value) -> Value {
    let mut details = details.clone();
    details[member] = value.clone();
    details
}

/// The refusal wording this service answers for parameters a custom policy alone
/// is configured from: the fixed text, naming each parameter by where the caller
/// stated it and the kind of policy that takes them.
fn custom_only_refusal(parameters: &[&str]) -> String {
    let (parameter, is) = if parameters.len() == 1 {
        ("parameter", "is")
    } else {
        ("parameters", "are")
    };
    format!(
        "The {parameter} {} {is} supported for custom policies only.",
        parameters
            .iter()
            .map(|member| format!("PolicyDetails.{member}"))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

/// Assert `answer` is the modelled refusal naming exactly `parameters`.
fn assert_refused(case: &str, parameters: &[&str], answer: &Answer) {
    assert_eq!(
        answer.status, INVALID_REQUEST_STATUS,
        "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with {:?}",
        answer.status, answer.body
    );
    assert!(
        answer.error_code().ends_with(INVALID_REQUEST_EXCEPTION),
        "case {case:?}: expected {INVALID_REQUEST_EXCEPTION}, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        at(&answer.body, "/Code"),
        json!(INVALID_PARAMETER_CODE),
        "case {case:?}: expected the {INVALID_PARAMETER_CODE:?} code, got {:?}",
        at(&answer.body, "/Code")
    );
    let expected = custom_only_refusal(parameters);
    assert_eq!(
        answer.message(),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.message()
    );
}

/// RULE — a member a custom policy alone is configured from, stated inside the
/// replacement configuration of an update addressing a policy of the
/// MultiAvailabilityZone class, is refused naming that parameter, and the stored
/// policy is left exactly as it was.
#[tokio::test]
async fn an_update_refuses_custom_only_parameters_for_a_policy_of_the_class() {
    for member in custom_policy_only_members() {
        let case = format!("{}: patched onto a MultiAvailabilityZone policy", member.case);
        let case = case.as_str();
        let router = emulator();
        let id = create_ok(&router, case, class_create("a policy of the class")).await;
        let before = get(&router, case, &id).await;

        let replacement = stating(&json!({}), member.member, &member.value);
        let answer = update(&router, &id, json!({"PolicyDetails": replacement})).await;
        assert_refused(case, &[member.member], &answer);
        assert_eq!(
            get(&router, case, &id).await.policy(),
            before.policy(),
            "case {case:?}: a refused update must leave the stored policy exactly as it was"
        );

        // And the same member stated beside the language such a policy's
        // configuration IS written in is refused just the same: the refusal is
        // about the member, not about the rest of the structure.
        let replacement = stating(
            &json!({"PolicyLanguage": SIMPLIFIED}),
            member.member,
            &member.value,
        );
        let answer = update(&router, &id, json!({"PolicyDetails": replacement})).await;
        assert_refused(case, &[member.member], &answer);
        assert_eq!(
            get(&router, case, &id).await.policy(),
            before.policy(),
            "case {case:?}: a refused update must leave the stored policy exactly as it was"
        );
    }
}

/// A replacement stating SEVERAL of those members is refused naming every one it
/// stated, once each, in the order `PolicyDetails` declares them.
#[tokio::test]
async fn the_refusal_names_every_custom_only_parameter_the_replacement_stated() {
    let case = "a whole custom snapshot configuration patched onto a policy of the class";
    let router = emulator();
    let id = create_ok(&router, case, class_create("a policy of the class")).await;
    let before = get(&router, case, &id).await;

    let answer = update(
        &router,
        &id,
        json!({"PolicyDetails": custom_snapshot_details()}),
    )
    .await;
    assert_refused(case, &["ResourceTypes", "TargetTags", "Schedules"], &answer);
    assert_eq!(
        get(&router, case, &id).await.policy(),
        before.policy(),
        "case {case:?}: a refused update must leave the stored policy exactly as it was"
    );

    // And the event-based pair, which sits at the other end of the declaration
    // order.
    let case = "an event-based configuration patched onto a policy of the class";
    let answer = update(&router, &id, json!({"PolicyDetails": event_based_details()})).await;
    assert_refused(case, &["EventSource", "Actions"], &answer);
    assert_eq!(
        get(&router, case, &id).await.policy(),
        before.policy(),
        "case {case:?}: a refused update must leave the stored policy exactly as it was"
    );
}

/// The other side of the rule: the very same member is accepted by an update of a
/// CUSTOM policy of the kind it belongs to and reported by a later read, so the
/// refusal above is about the kind of policy addressed and not about the member
/// being unwritable.
#[tokio::test]
async fn a_custom_policy_takes_every_one_of_those_parameters() {
    let router = emulator();
    for member in custom_policy_only_members() {
        let case = format!("{}: patched onto a custom policy of its own kind", member.case);
        let case = case.as_str();
        // The policy is created stating this row's value, because an update may
        // not change what a policy targets or manages.
        let details = stating(&(member.custom_details)(), member.member, &member.value);
        let id = create_ok(
            &router,
            case,
            json!({
                "ExecutionRoleArn": role_arn(),
                "Description": "a custom policy to patch",
                "State": "ENABLED",
                "PolicyDetails": details.clone(),
            }),
        )
        .await;
        let answer = update(&router, &id, json!({"PolicyDetails": details})).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        );
        let pointer = format!("/PolicyDetails/{}", member.member);
        let read = get(&router, case, &id).await;
        assert_ne!(
            at(read.policy(), &pointer),
            Value::Null,
            "case {case:?}: expected {pointer} to be reported after the update"
        );
    }
}

/// The refusal is no WIDER than the rule: the members a policy of the class IS
/// configured from are still accepted inside a replacement configuration, and a
/// later read reports them.
#[tokio::test]
async fn the_members_a_policy_of_the_class_is_configured_from_stay_accepted() {
    // Source: `smithy_query(query="shape", shape="PolicyDetails")` — `CopyTags`
    // and `Exclusions` open "[Default and MultiAvailabilityZone policies only]",
    // `CrossRegionCopyConfiguration` "[MultiAvailabilityZone policies only]",
    // `ResourceType` "[MultiAvailabilityZone policies only] For
    // MultiAvailabilityZone policies, this value is always `VOLUME`", and
    // `PolicyLanguage` names the language such a configuration is written in.
    let accepted: Vec<(&str, Value)> = vec![
        ("PolicyLanguage", json!(SIMPLIFIED)),
        ("ResourceType", json!(CLASS_TARGET)),
        ("CopyTags", json!(true)),
        (
            "Exclusions",
            json!({"ExcludeTags": [{"Key": "skip", "Value": "never"}]}),
        ),
        (
            "CrossRegionCopyConfiguration",
            json!({
                "CopyInterval": {"Interval": 3, "IntervalUnit": "HOURS"},
                "Destinations": [{"TargetRegion": OTHER_REGION}],
            }),
        ),
    ];
    for (member, value) in accepted {
        let case = format!("{member} patched onto a MultiAvailabilityZone policy");
        let case = case.as_str();
        let router = emulator();
        let id = create_ok(&router, case, class_create("a policy of the class")).await;

        let replacement = stating(&json!({}), member, &value);
        let answer = update(&router, &id, json!({"PolicyDetails": replacement})).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        );
        let pointer = format!("/PolicyDetails/{member}");
        let read = get(&router, case, &id).await;
        assert_eq!(
            at(read.policy(), &pointer),
            value,
            "case {case:?}: expected {pointer} to report {value:?}, got {:?}",
            at(read.policy(), &pointer)
        );
    }
}

/// What follows from the rule for the listing filters: `targetTags` reads the
/// target tags out of a policy's schedules, and a policy of the class states no
/// schedules, so no update can make the filter select one — while the custom
/// policy that does state them is selected.
#[tokio::test]
async fn no_update_makes_a_target_tag_filter_select_a_policy_of_the_class() {
    let case = "a target tag patched onto a policy of the class";
    let router = emulator();
    let classed = create_ok(&router, case, class_create("a policy of the class")).await;
    let custom = create_ok(
        &router,
        case,
        json!({
            "ExecutionRoleArn": role_arn(),
            "Description": "a custom policy targeting the same tag",
            "State": "ENABLED",
            "PolicyDetails": custom_snapshot_details(),
        }),
    )
    .await;

    let answer = update(
        &router,
        &classed,
        json!({"PolicyDetails": {
            "TargetTags": [{"Key": "backup", "Value": "daily"}],
            "Schedules": [{
                "Name": "daily",
                "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"},
                "RetainRule": {"Count": 7},
            }],
        }}),
    )
    .await;
    assert_refused(case, &["TargetTags", "Schedules"], &answer);

    let selected = call(&router, "GET", "/policies?targetTags=backup%3Ddaily", None)
        .await
        .listed_ids();
    assert_eq!(
        selected,
        vec![custom.clone()],
        "case {case:?}: the target-tag filter must select only the custom policy that states \
         the tag, got {selected:?} ({classed} is the policy of the class)"
    );
}
