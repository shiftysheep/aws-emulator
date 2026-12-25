// SPDX-License-Identifier: CC0-1.0

//! Which VALUES of a configuration member the TYPE of policy a request writes
//! admits, end to end over HTTP.
//!
//! The rule under test: a documented "[... policies only]" sentence attached to
//! ONE value of a configuration member restricts that value exactly as the same
//! sentence attached to a member restricts the member, so a request stating the
//! value for a policy of a type the value's own bullet does not name is refused
//! — `InvalidRequestException` (HTTP 400, `Code` `InvalidParameter`) naming the
//! type the policy manages and the member the caller has to correct — and
//! nothing is stored or changed, while the member's other values keep the wider
//! set its own bracket admits.
//!
//! The value the model attaches such a sentence to is
//! `PolicyDetails$ResourceLocations`'s `LOCAL_ZONE`: the member opens "[Custom
//! snapshot and AMI policies only] The location of the resources to backup" and
//! the bullet that tells a caller to state `LOCAL_ZONE` opens "[Custom snapshot
//! policies only] If the source resources are located in a Local Zone, specify
//! `LOCAL_ZONE`", while the `CLOUD` and `OUTPOST` bullets beside it carry no
//! bracket of their own (`smithy_query(query="doc", shape="PolicyDetails",
//! member="ResourceLocations")`).
//!
//! The rows span what the rule generalises over: every `ResourceLocationValues`
//! member as the value stated — the restricted one and the two the member's own
//! bracket admits more widely, neither of which the issue behind this suite
//! cited — every `PolicyTypeValues` member as the type of the policy written
//! plus the configuration that states no type at all and so asks for the
//! documented default, both `ResourceTypeValues` members as what that policy
//! targets, and both the create and the update path.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests are signed for.
const REGION: &str = "us-east-1";

/// A destination Region for an event-based policy's copy action, matching
/// `TargetRegion`'s `^([a-z]+-){2,3}\d$`.
const OTHER_REGION: &str = "us-west-2";

/// The modelled client error this service answers for a refused parameter, its
/// `@httpError` status and its `Code`.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// Every `PolicyTypeValues` member, verbatim from the model
/// (`smithy_query(query="shape", shape="PolicyTypeValues")`): the type that
/// "manages the lifecycle of Amazon EBS snapshots", the one that manages
/// "EBS-backed AMIs", and the one that "performs specific actions when a defined
/// event occurs".
const SNAPSHOT_POLICY_TYPE: &str = "EBS_SNAPSHOT_MANAGEMENT";
const IMAGE_POLICY_TYPE: &str = "IMAGE_MANAGEMENT";
const EVENT_BASED_POLICY_TYPE: &str = "EVENT_BASED_POLICY";

/// Every `ResourceLocationValues` member (`smithy_query(query="shape",
/// shape="ResourceLocationValues")`), in the order the member's own bullets
/// document them: resources in a Region, resources on an Outpost and resources
/// in a Local Zone.
const RESOURCE_LOCATION_VALUES: [&str; 3] = ["CLOUD", "OUTPOST", "LOCAL_ZONE"];

/// The one `ResourceLocationValues` member whose own bullet carries a bracket of
/// its own: "[Custom snapshot policies only] If the source resources are located
/// in a Local Zone, specify `LOCAL_ZONE`".
const LOCAL_ZONE_RESOURCE_LOCATION: &str = "LOCAL_ZONE";

/// Both `ResourceTypeValues` members (`smithy_query(query="shape",
/// shape="ResourceTypeValues")`), which is what a custom policy states as the
/// resource it targets.
const RESOURCE_TYPE_VALUES: [&str; 2] = ["VOLUME", "INSTANCE"];

/// The member a refusal of this family names, by its own model name alone.
const RESOURCE_LOCATIONS_MEMBER: &str = "ResourceLocations";

/// An `ExecutionRoleArn` satisfying `^arn:aws(-[a-z]{1,4}){0,2}:iam::\d+:role/`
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

/// A SigV4 credential scope naming this service in `REGION` — what routes the
/// request to dlm.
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

/// The refusal wording this service answers for parameters the type of policy
/// does not admit: the fixed text, the policy type wrapped in braces, and the
/// parameter name of each member refused.
fn invalid_for_policy_type(policy_type: &str, members: &[&str]) -> String {
    format!(
        "The following parameter(s) are invalid for Policy Type {{{policy_type}}}: {}",
        members.join(", ")
    )
}

/// Assert `answer` is the modelled refusal naming exactly `members` for
/// `policy_type`.
fn assert_refused_for_policy_type(case: &str, answer: &Answer, policy_type: &str, members: &[&str]) {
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
    let expected = invalid_for_policy_type(policy_type, members);
    assert_eq!(
        answer.message(),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.message()
    );
}

/// A schedule the service accepts on its own: an interval-driven creation rule
/// (`CreateRule$Interval`'s supported values include 24) and count-based
/// retention. It states no `CreateRule$Location`, which is "[Custom snapshot
/// policies only]", so every row below states the resource location alone.
fn good_schedule() -> Value {
    json!({
        "Name": "daily",
        "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"},
        "RetainRule": {"Count": 2},
    })
}

/// A complete custom configuration targeting `target` and saying its resources
/// live in `resource_location`, of `policy_type` when the row states one.
fn details_for(policy_type: Option<&str>, target: &str, resource_location: &str) -> Value {
    let mut details = json!({
        // `ResourceTypeValuesList` is `@length(min: 1, max: 1)`, so a custom
        // policy targets exactly one resource type, and `ResourceLocationList`
        // is `@length(min: 1, max: 1)`, so it states one location.
        "ResourceTypes": [target],
        "ResourceLocations": [resource_location],
        "TargetTags": [{"Key": "backup", "Value": "daily"}],
        "Schedules": [good_schedule()],
    });
    if let Some(policy_type) = policy_type {
        details["PolicyType"] = json!(policy_type);
    }
    details
}

/// An event-based policy's configuration: the event that activates it and the
/// action it performs.
fn event_based_details() -> Value {
    json!({
        "PolicyType": EVENT_BASED_POLICY_TYPE,
        "EventSource": {
            "Type": "MANAGED_CWE",
            "Parameters": {
                "EventType": "shareSnapshot",
                "SnapshotOwner": ["000000000000"],
                "DescriptionRegex": "^.*$",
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

/// One row: the type the policy states (or none at all), what it targets and
/// where it says its resources live.
struct Case {
    case: String,
    policy_type: Option<&'static str>,
    target: &'static str,
    resource_location: &'static str,
    /// The `PolicyTypeValues` member the policy MANAGES, which a refusal names:
    /// the type the configuration states, else the documented default
    /// ("The default is `EBS_SNAPSHOT_MANAGEMENT`").
    managed: &'static str,
    /// Whether the value stated is one that type's own bullet admits.
    admitted: bool,
}

/// The table: every `ResourceLocationValues` member against every type a
/// schedule-driven configuration can manage, including the one it states no type
/// for, on both resource types such a policy can target.
fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for policy_type in [Some(SNAPSHOT_POLICY_TYPE), Some(IMAGE_POLICY_TYPE), None] {
        let managed = policy_type.unwrap_or(SNAPSHOT_POLICY_TYPE);
        for target in RESOURCE_TYPE_VALUES {
            for resource_location in RESOURCE_LOCATION_VALUES {
                let stated = policy_type.unwrap_or("no type");
                cases.push(Case {
                    case: format!(
                        "a {stated} policy targeting {target} whose resources live in \
                         {resource_location}"
                    ),
                    policy_type,
                    target,
                    resource_location,
                    managed,
                    admitted: resource_location != LOCAL_ZONE_RESOURCE_LOCATION
                        || managed == SNAPSHOT_POLICY_TYPE,
                });
            }
        }
    }
    cases
}

/// RULE — a value a member's own bullet documents for one policy type is refused
/// for a policy of another type, naming that type and the member, and stored
/// nowhere; the member's other values are admitted for every type its own
/// bracket names and are reported back by a read.
#[tokio::test]
async fn a_create_judges_the_value_its_own_bullet_restricts() {
    let router = emulator();

    for Case {
        case,
        policy_type,
        target,
        resource_location,
        managed,
        admitted,
    } in cases()
    {
        let case = case.as_str();
        let details = details_for(policy_type, target, resource_location);
        let before = policy_count(&router).await;
        let answer = create(&router, case, &details).await;

        if admitted {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected HTTP 200, got {} with {:?}",
                answer.status, answer.body
            );
            let stored = read_details(&router, case, &answer.policy_id()).await;
            assert_eq!(
                at(&stored, "/ResourceLocations"),
                json!([resource_location]),
                "case {case:?}: expected the stored location {:?}, got {:?}",
                json!([resource_location]),
                at(&stored, "/ResourceLocations")
            );
            assert_eq!(
                at(&stored, "/PolicyType"),
                json!(managed),
                "case {case:?}: expected the stored type {managed:?}, got {:?}",
                at(&stored, "/PolicyType")
            );
        } else {
            assert_refused_for_policy_type(
                case,
                &answer,
                managed,
                &[RESOURCE_LOCATIONS_MEMBER],
            );
            assert_eq!(
                policy_count(&router).await,
                before,
                "case {case:?}: a refused create must leave no policy behind"
            );
        }
    }
}

/// RULE, on the replacement-configuration path — the same table judged by
/// `UpdateLifecyclePolicy`, against the type the addressed policy manages, which
/// an update cannot change. A refused replacement leaves the stored
/// configuration exactly as it was.
#[tokio::test]
async fn an_update_judges_the_value_its_own_bullet_restricts() {
    let router = emulator();

    for Case {
        case,
        policy_type,
        target,
        resource_location,
        managed,
        admitted,
    } in cases()
    {
        let case = case.as_str();
        // The policy the replacement is applied to: the same configuration
        // saying its resources live in a Region, a value every type admits.
        let base = details_for(policy_type, target, RESOURCE_LOCATION_VALUES[0]);
        let created = create(&router, case, &base).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from CreateLifecyclePolicy, got {} with {:?}",
            created.status, created.body
        );
        let id = created.policy_id();
        let stored_before = read_details(&router, case, &id).await;

        let replacement = details_for(policy_type, target, resource_location);
        let answer = update(&router, &id, &replacement).await;

        if admitted {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected HTTP 200, got {} with {:?}",
                answer.status, answer.body
            );
            let stored = read_details(&router, case, &id).await;
            assert_eq!(
                at(&stored, "/ResourceLocations"),
                json!([resource_location]),
                "case {case:?}: expected the stored location {:?}, got {:?}",
                json!([resource_location]),
                at(&stored, "/ResourceLocations")
            );
        } else {
            assert_refused_for_policy_type(
                case,
                &answer,
                managed,
                &[RESOURCE_LOCATIONS_MEMBER],
            );
            let stored = read_details(&router, case, &id).await;
            assert_eq!(
                stored, stored_before,
                "case {case:?}: a refused update must leave the stored configuration unchanged, \
                 it became {stored:?}"
            );
        }
    }
}

/// RULE, where both readings of one member refuse it — a policy whose type may
/// state the member NOWHERE and states the restricted value for it is refused
/// for that member ONCE: the member is the one parameter the caller has to
/// remove, whichever sentence about it the request fell outside.
#[tokio::test]
async fn the_member_is_named_once_when_both_sentences_refuse_it() {
    let router = emulator();

    let case = "an event-based policy whose resources live in a Local Zone";
    let mut details = event_based_details();
    details[RESOURCE_LOCATIONS_MEMBER] = json!([LOCAL_ZONE_RESOURCE_LOCATION]);

    let before = policy_count(&router).await;
    let answer = create(&router, case, &details).await;
    assert_refused_for_policy_type(
        case,
        &answer,
        EVENT_BASED_POLICY_TYPE,
        &[RESOURCE_LOCATIONS_MEMBER],
    );
    assert_eq!(
        policy_count(&router).await,
        before,
        "case {case:?}: a refused create must leave no policy behind"
    );
}
