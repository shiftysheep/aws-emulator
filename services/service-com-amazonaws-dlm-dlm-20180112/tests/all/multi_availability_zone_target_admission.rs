// SPDX-License-Identifier: CC0-1.0

//! Which configuration members a policy of the MultiAvailabilityZone class may
//! state, end to end over HTTP.
//!
//! The rule under test: a write judges the members documented for one target
//! resource type only against the target the policy it writes HOLDS — "The set
//! of valid parameters depends on the combination of policy type and target
//! resource type" (`smithy_query(query="shape", shape="Parameters")`) — and a
//! policy of the MultiAvailabilityZone class holds one: `PolicyDetails$
//! ResourceType` is "[MultiAvailabilityZone policies only] For
//! MultiAvailabilityZone policies, this value is always `VOLUME`"
//! (`smithy_query(query="doc", shape="PolicyDetails", member="ResourceType")`),
//! which is also the value a read of such a policy reports. So a replacement
//! configuration stating a member documented for instance-targeting policies is
//! refused for one with `InvalidRequestException` (HTTP 400, `Code`
//! `InvalidParameter`) before anything is changed, exactly as it is for any other
//! policy that targets volumes, and a member volume-targeting policies take is
//! applied and reported by a later read.
//!
//! The update path is where a policy of the class states a configuration
//! structure at all: a CREATE of one "specif[ies] the request parameters in the
//! request body. You can't use the PolicyDetails request structure"
//! (`policy_class_states_its_parameters_in_the_request_body.rs`).
//!
//! Which members of that structure such a policy may state at all is decided
//! before any target is judged: `Schedules`, `Parameters`, `ResourceTypes`,
//! `TargetTags`, `ResourceLocations`, `EventSource` and `Actions` are documented
//! for a CUSTOM policy alone (`smithy_query(query="shape",
//! shape="PolicyDetails")`), and a policy of this class is no custom policy
//! (`PolicyDetails$PolicyLanguage`: "`SIMPLIFIED` To create a default or
//! MultiAvailabilityZone policy. `STANDARD` To create a custom policy"), so a
//! replacement stating one of them is refused for its KIND. The table below is
//! therefore driven on a policy of the class for every member it may state — the
//! `Exclusions` ones, "[Default and MultiAvailabilityZone policies only]" — and
//! the members that sit inside a structure only a custom policy states are
//! refused for the kind on one and for the target on a custom policy that targets
//! volumes.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the
//! same path a client takes.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests are signed for.
const REGION: &str = "us-east-1";

/// An `ExecutionRoleArn` in the emulator's own account, so `iam:PassRole` is
/// granted.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AWSDataLifecycleManagerDefaultRole";

/// The only value `PolicyClassValues` admits (`smithy_query(query="shape",
/// shape="PolicyClassValues")`), the class that "Creates a MultiAvailabilityZone
/// policy".
const MULTI_AVAILABILITY_ZONE_CLASS: &str = "MULTI_AVAILABILITY_ZONE_POLICY";

/// The `ResourceTypeValues` member a policy of that class holds, the value its
/// own documented paragraph fixes.
const CLASS_TARGET: &str = "VOLUME";

/// The other `ResourceTypeValues` member (`smithy_query(query="shape",
/// shape="ResourceTypeValues")`), the target whose policies take the members
/// refused below.
const OTHER_TARGET: &str = "INSTANCE";

/// The `PolicyLanguage` a policy of the class is configured in: `SIMPLIFIED` is
/// documented "To create a default or MultiAvailabilityZone policy"
/// (`smithy_query(query="doc", shape="PolicyDetails", member="PolicyLanguage")`),
/// and an update may not change it.
const CLASS_POLICY_LANGUAGE: &str = "SIMPLIFIED";

/// The modelled client error a refused parameter is answered with, its
/// `@httpError` status and its `Code`.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// A creation frequency a schedule that archives its snapshots may run at:
/// `CreateRule`'s note requires one of at least 28 days beside an `ArchiveRule`,
/// which no interval form states, so the archiving row states a cron expression.
const MONTHLY_CRON: &str = "cron(0 0 1 * ? *)";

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

/// The value at `pointer`, or `Value::Null`.
fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// A create request carrying `configuration` on top of the members the model
/// marks `@required`.
fn create_request(description: &str, configuration: Value) -> Value {
    let mut request = json!({
        "ExecutionRoleArn": ROLE_ARN,
        "Description": described(description),
        "State": "ENABLED",
    });
    for (member, value) in configuration
        .as_object()
        .expect("a configuration is a JSON object")
    {
        request[member] = value.clone();
    }
    request
}

/// `text` as a `PolicyDescription`: the member is `@pattern(^[0-9A-Za-z _-]+$)`,
/// so a case name is spelled in the characters it admits.
fn described(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, ' ' | '_' | '-') {
                character
            } else {
                '-'
            }
        })
        .collect()
}

/// The schedule the complete configurations below carry: the interval form of the
/// creation rule and count-based retention.
fn good_schedule(name: &str) -> Value {
    json!({
        "Name": name,
        "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"},
        "RetainRule": {"Count": 7},
    })
}

/// The schedule the archiving row carries, whose creation frequency is one a
/// schedule that archives may run at.
fn archiving_schedule() -> Value {
    json!({
        "Name": "archived",
        "CreateRule": {"CronExpression": MONTHLY_CRON},
        "RetainRule": {"Count": 2},
    })
}

/// Which KIND of policy a row is driven on: the class under test, and the other
/// kind of policy that targets volumes and can state the same members — a CUSTOM
/// policy, which names its target as `PolicyDetails$ResourceTypes` instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    MultiAvailabilityZone,
    Custom,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::MultiAvailabilityZone => "a MultiAvailabilityZone policy",
            Kind::Custom => "a custom policy targeting VOLUME",
        }
    }

    /// The create of a policy of this kind, which targets volumes either way.
    fn create_configuration(self) -> Value {
        match self {
            Kind::MultiAvailabilityZone => json!({"PolicyClass": MULTI_AVAILABILITY_ZONE_CLASS}),
            Kind::Custom => json!({"PolicyDetails": custom_details(json!([good_schedule("daily")]))}),
        }
    }

    /// A complete replacement configuration for a policy of this kind carrying
    /// `schedules`, WITHOUT the member a row patches onto it.
    ///
    /// A policy of the class may state no member a CUSTOM policy alone is
    /// configured from, `Schedules` among them, so its replacement carries the
    /// language its configuration is written in and carries the schedule list
    /// only for a row whose member sits inside one — the very configuration such
    /// a policy is refused for its kind.
    fn replacement(self, parent: &str, schedules: Value) -> Value {
        match self {
            Kind::MultiAvailabilityZone => {
                let mut details = json!({"PolicyLanguage": CLASS_POLICY_LANGUAGE});
                if parent.starts_with("/Schedules") {
                    details["Schedules"] = schedules;
                }
                details
            }
            Kind::Custom => custom_details(schedules),
        }
    }

    /// Whether a policy of this kind may state the configuration member at
    /// `parent` at all.
    ///
    /// The structures a row's member sits in are `Schedules` and `Parameters`,
    /// both documented "[Custom snapshot (and AMI) policies only]", and
    /// `Exclusions`, "[Default and MultiAvailabilityZone policies only]"
    /// (`smithy_query(query="shape", shape="PolicyDetails")`), so a policy of the
    /// class states the `Exclusions` members and neither of the others.
    fn states(self, parent: &str) -> bool {
        match self {
            Kind::Custom => true,
            Kind::MultiAvailabilityZone => !CUSTOM_POLICY_ONLY_MEMBERS
                .iter()
                .any(|member| parent.starts_with(&format!("/{member}"))),
        }
    }

    /// The member a read of such a policy reports its target in, and the value
    /// it reports: a policy of the class HOLDS `PolicyDetails$ResourceType`
    /// ("this value is always `VOLUME`") and a custom policy names
    /// `PolicyDetails$ResourceTypes` instead. Both target volumes, which is what
    /// makes the two kinds comparable.
    fn reported_target(self) -> (&'static str, Value) {
        match self {
            Kind::MultiAvailabilityZone => ("/ResourceType", json!(CLASS_TARGET)),
            Kind::Custom => ("/ResourceTypes", json!([CLASS_TARGET])),
        }
    }
}

/// A complete custom EBS snapshot configuration targeting volumes: the members
/// such a policy is built from — `ResourceTypes`, `TargetTags` and `Schedules`.
fn custom_details(schedules: Value) -> Value {
    json!({
        "PolicyType": "EBS_SNAPSHOT_MANAGEMENT",
        "ResourceTypes": [CLASS_TARGET],
        "TargetTags": [{"Key": "backup", "Value": "daily"}],
        "Schedules": schedules,
    })
}

/// The `PolicyDetails` members a CUSTOM policy alone is configured from, in the
/// order the structure declares them — which is the order a refusal names them
/// in.
///
/// Source: `smithy_query(query="shape", shape="PolicyDetails")` —
/// `ResourceTypes` opens "[Custom snapshot policies only]",
/// `ResourceLocations`, `TargetTags`, `Schedules` and `Parameters` "[Custom
/// snapshot and AMI policies only]", and `EventSource` and `Actions`
/// "[Event-based policies only]", every one of those a kind of custom policy.
const CUSTOM_POLICY_ONLY_MEMBERS: [&str; 7] = [
    "ResourceTypes",
    "ResourceLocations",
    "TargetTags",
    "Schedules",
    "Parameters",
    "EventSource",
    "Actions",
];

/// The members of that set `details` states, each qualified by the structure it
/// sits in, as a refusal names a parameter stated inside the configuration.
fn custom_policy_only_members_of(details: &Value) -> Vec<String> {
    CUSTOM_POLICY_ONLY_MEMBERS
        .into_iter()
        .filter(|member| details.get(member).is_some())
        .map(|member| format!("PolicyDetails.{member}"))
        .collect()
}

/// The refusal wording this service answers for members a CUSTOM policy alone is
/// configured from, stated by a request for a policy of another kind: the fixed
/// text, naming each parameter refused and the kind of policy that takes them.
fn supported_for_custom_policies_only(members: &[String]) -> String {
    let (parameter, is) = if members.len() == 1 {
        ("parameter", "is")
    } else {
        ("parameters", "are")
    };
    format!(
        "The {parameter} {} {is} supported for custom policies only.",
        members.join(", ")
    )
}

/// Assert `answer` is the modelled refusal naming exactly `members` as parameters
/// a custom policy alone is configured from.
fn assert_refused_for_kind(case: &str, answer: &Answer, members: &[String]) {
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
    let expected = supported_for_custom_policies_only(members);
    assert_eq!(
        answer.message(),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.message()
    );
}

/// One configuration member whose own documentation names a target resource type,
/// with the targets it admits and where a request states it.
struct TargetRestricted {
    case: &'static str,
    /// The member's own wire name, as the request states it and as a refusal
    /// reports it.
    member: &'static str,
    /// Every `ResourceTypeValues` member whose policies its documentation admits
    /// it for — so a row is refused exactly when the policy's target is not among
    /// them.
    admitted: &'static [&'static str],
    /// The JSON pointer, inside the replacement configuration, of the structure
    /// that carries the member.
    parent: &'static str,
    /// Whether a CUSTOM policy of no class can state the member at all: the
    /// `Exclusions` members are "[Default and MultiAvailabilityZone policies
    /// only]", so a custom policy is refused them for its KIND before any target
    /// is judged.
    stated_by_a_custom_policy: bool,
    /// The schedules the configuration carries for this row.
    schedules: fn() -> Value,
    /// The value a request states for it.
    value: Value,
}

/// Every configuration member a policy of this class could state whose own
/// documentation names a target resource type, each with a value its shape
/// admits.
///
/// Source: `smithy_query(query="shape", shape="Schedule")` — `VariableTags` opens
/// "[AMI policies and snapshot policies that target instances only]" and
/// `ArchiveRule` "[Custom snapshot policies that target volumes only]";
/// `smithy_query(query="shape", shape="CreateRule")`, where `Scripts` opens
/// "[Custom snapshot policies that target instances only]";
/// `smithy_query(query="shape", shape="Parameters")`, where `ExcludeBootVolume`
/// and `ExcludeDataVolumeTags` both open the same way; and
/// `smithy_query(query="shape", shape="Exclusions")`, where `ExcludeBootVolumes`
/// and `ExcludeVolumeTypes` are "[Default and MultiAvailabilityZone policies for
/// EBS snapshots only]" — a policy for EBS snapshots targets volumes — while
/// `ExcludeTags` names "the volumes or instances to exclude" and so no target at
/// all.
fn target_restricted_members() -> Vec<TargetRestricted> {
    vec![
        TargetRestricted {
            case: "VariableTags resolved from the instance, on a schedule",
            member: "VariableTags",
            admitted: &[OTHER_TARGET],
            parent: "/Schedules/0",
            stated_by_a_custom_policy: true,
            schedules: || json!([good_schedule("daily")]),
            value: json!([{"Key": "tracker", "Value": "$(instance-id)"}]),
        },
        TargetRestricted {
            // The same member on a LATER element of `Schedules`: every schedule
            // is judged, and the member is named the same way wherever it sits.
            case: "VariableTags resolved from the clock, on the second schedule",
            member: "VariableTags",
            admitted: &[OTHER_TARGET],
            parent: "/Schedules/1",
            stated_by_a_custom_policy: true,
            schedules: || json!([good_schedule("daily"), good_schedule("weekly")]),
            value: json!([{"Key": "stamped", "Value": "$(timestamp)"}]),
        },
        TargetRestricted {
            case: "Scripts automating VSS backups on a creation rule",
            member: "Scripts",
            admitted: &[OTHER_TARGET],
            parent: "/Schedules/0/CreateRule",
            stated_by_a_custom_policy: true,
            schedules: || json!([good_schedule("daily")]),
            value: json!([{"ExecutionHandler": "AWS_VSS_BACKUP"}]),
        },
        TargetRestricted {
            case: "Parameters excluding the boot volume",
            member: "ExcludeBootVolume",
            admitted: &[OTHER_TARGET],
            parent: "/Parameters",
            stated_by_a_custom_policy: true,
            schedules: || json!([good_schedule("daily")]),
            value: json!(true),
        },
        TargetRestricted {
            case: "Parameters excluding tagged data volumes",
            member: "ExcludeDataVolumeTags",
            admitted: &[OTHER_TARGET],
            parent: "/Parameters",
            stated_by_a_custom_policy: true,
            schedules: || json!([good_schedule("daily")]),
            value: json!([{"Key": "data", "Value": "exclude"}]),
        },
        TargetRestricted {
            // The member restricted to the target the class fixes, so the rule
            // is exercised in both directions.
            case: "an ArchiveRule on a schedule",
            member: "ArchiveRule",
            admitted: &[CLASS_TARGET],
            parent: "/Schedules/0",
            stated_by_a_custom_policy: true,
            schedules: archiving_schedule_list,
            value: json!({"RetainRule": {"RetentionArchiveTier": {"Count": 90}}}),
        },
        TargetRestricted {
            case: "Exclusions excluding boot volumes",
            member: "ExcludeBootVolumes",
            admitted: &[CLASS_TARGET],
            parent: "/Exclusions",
            stated_by_a_custom_policy: false,
            schedules: || json!([good_schedule("daily")]),
            value: json!(true),
        },
        TargetRestricted {
            // `ExcludeVolumeTypesList` is `@length(max: 6)`; two entries sit
            // inside it.
            case: "Exclusions excluding two volume types",
            member: "ExcludeVolumeTypes",
            admitted: &[CLASS_TARGET],
            parent: "/Exclusions",
            stated_by_a_custom_policy: false,
            schedules: || json!([good_schedule("daily")]),
            value: json!(["gp2", "io1"]),
        },
        TargetRestricted {
            // The member of the same structure whose sentence names NEITHER
            // target, so no target refuses it.
            case: "Exclusions excluding tagged resources",
            member: "ExcludeTags",
            admitted: &[CLASS_TARGET, OTHER_TARGET],
            parent: "/Exclusions",
            stated_by_a_custom_policy: false,
            schedules: || json!([good_schedule("daily")]),
            value: json!([{"Key": "skip", "Value": "true"}]),
        },
    ]
}

/// The schedules of the archiving row, as a row's `schedules` function.
fn archiving_schedule_list() -> Value {
    json!([archiving_schedule()])
}

/// `details` with `member` stated inside the structure at `parent`, creating that
/// structure when the configuration carries none.
fn stating(mut details: Value, parent: &str, member: &str, value: &Value) -> Value {
    if details.pointer(parent).is_none() {
        let (holder, name) = parent
            .rsplit_once('/')
            .expect("a parent pointer names the structure it sits in");
        details
            .pointer_mut(if holder.is_empty() { "" } else { holder })
            .expect("the configuration carries the structure's own parent")[name] = json!({});
    }
    let holder = details
        .pointer_mut(parent)
        .expect("the configuration carries the member's parent structure");
    holder[member] = value.clone();
    details
}

/// The refusal wording this service answers for members the resource type a
/// policy targets does not admit: the fixed text, the target in braces and the
/// modeled member name of each member refused.
fn invalid_for_target(target: &str, members: &[&str]) -> String {
    format!(
        "The following parameter(s) are invalid for Resource Type {{{target}}}: {}",
        members.join(", ")
    )
}

/// Assert `answer` is the modelled refusal naming exactly `members` for `target`.
fn assert_refused_for_target(case: &str, answer: &Answer, target: &str, members: &[&str]) {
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
    let expected = invalid_for_target(target, members);
    assert_eq!(
        answer.message(),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.message()
    );
}

/// Create a policy of `kind` and answer its id beside the configuration a read
/// reports for it.
async fn created_policy(router: &MultiServiceRouter, case: &str, kind: Kind) -> (String, Value) {
    let answer = create(router, create_request(case, kind.create_configuration())).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the subject policy must be created, got {} with {:?}",
        answer.status, answer.body
    );
    let id = answer.policy_id();
    let stored = at(get(router, &id).await.policy(), "/PolicyDetails");
    let (pointer, target) = kind.reported_target();
    assert_eq!(
        at(&stored, pointer),
        target,
        "case {case:?}: the subject policy must report {pointer} as {target:?}, got {:?}",
        at(&stored, pointer)
    );
    (id, stored)
}

/// RULE — an update of a policy of the MultiAvailabilityZone class is judged
/// against the `VOLUME` its class fixes for every member such a policy may state:
/// a member volume-targeting policies take (and one no sentence restricts) is
/// applied and read back. A member that sits inside a structure a CUSTOM policy
/// alone is configured from is refused for the policy's KIND before any target is
/// judged, naming that structure, and changes nothing.
///
/// The rows span every member of the admission table, both directions of the
/// restriction, a member of each structure a configuration nests, the first and a
/// later element of `Schedules`, and the member whose sentence names no target at
/// all.
#[tokio::test]
async fn a_policy_of_the_class_is_judged_against_the_volume_target_it_holds() {
    for row in target_restricted_members() {
        let case = format!("{} patched onto {}", row.case, Kind::MultiAvailabilityZone.label());
        let case = case.as_str();
        let router = emulator();
        let (id, stored) = created_policy(&router, case, Kind::MultiAvailabilityZone).await;

        let details = stating(
            Kind::MultiAvailabilityZone.replacement(row.parent, (row.schedules)()),
            row.parent,
            row.member,
            &row.value,
        );
        let answer = update(&router, &id, json!({"PolicyDetails": details.clone()})).await;
        let pointer = format!("/PolicyDetails{}/{}", row.parent, row.member);

        if !Kind::MultiAvailabilityZone.states(row.parent) {
            assert_refused_for_kind(case, &answer, &custom_policy_only_members_of(&details));
            let after = at(get(&router, &id).await.policy(), "/PolicyDetails");
            assert_eq!(
                after, stored,
                "case {case:?}: a refused update must leave the stored policy as it was, got {after:?}"
            );
        } else if row.admitted.contains(&CLASS_TARGET) {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected HTTP 200, got {} with {:?}",
                answer.status, answer.body
            );
            let read = get(&router, &id).await;
            assert_eq!(
                at(read.policy(), &pointer),
                row.value,
                "case {case:?}: expected {pointer} to report {:?} after the update, got {:?}",
                row.value,
                at(read.policy(), &pointer)
            );
        } else {
            assert_refused_for_target(case, &answer, CLASS_TARGET, &[row.member]);
            let after = at(get(&router, &id).await.policy(), "/PolicyDetails");
            assert_eq!(
                after, stored,
                "case {case:?}: a refused update must leave the stored policy as it was, got {after:?}"
            );
        }
    }
}

/// One replacement configuration, refused for a policy of either kind by the rule
/// that reaches it first: a policy of the class may state no member a CUSTOM
/// policy alone is configured from, so it is refused for its KIND naming that
/// member, while a custom policy targeting `VOLUME` states them and is refused
/// for the TARGET naming the restricted member inside them. Neither stored policy
/// is touched.
///
/// The rows span every member the table refuses for a volume-targeting policy
/// that a custom policy of no class can state at all — the `Exclusions` members
/// are "[Default and MultiAvailabilityZone policies only]", so a custom policy is
/// refused them for its kind instead.
#[tokio::test]
async fn one_configuration_is_refused_for_either_kind_by_its_own_rule() {
    for row in target_restricted_members() {
        if row.admitted.contains(&CLASS_TARGET) || !row.stated_by_a_custom_policy {
            continue;
        }
        let case = format!("{} on a policy targeting {CLASS_TARGET}", row.case);
        let case = case.as_str();
        for kind in [Kind::MultiAvailabilityZone, Kind::Custom] {
            let router = emulator();
            let (id, stored) = created_policy(&router, case, kind).await;
            let details = stating(
                kind.replacement(row.parent, (row.schedules)()),
                row.parent,
                row.member,
                &row.value,
            );
            let answer = update(&router, &id, json!({"PolicyDetails": details.clone()})).await;
            if kind.states(row.parent) {
                assert_refused_for_target(case, &answer, CLASS_TARGET, &[row.member]);
            } else {
                assert_refused_for_kind(case, &answer, &custom_policy_only_members_of(&details));
            }
            let after = at(get(&router, &id).await.policy(), "/PolicyDetails");
            assert_eq!(
                after,
                stored,
                "case {case:?}: a refused update of {} must leave the stored policy as it was, \
                 got {after:?}",
                kind.label()
            );
        }
    }
}

/// An update stating SEVERAL refused members at once is refused naming every one
/// of them, once each, in the order the configuration declares them: for a policy
/// of the class the structures a custom policy alone states — `Schedules` before
/// `Parameters` — and for a custom policy targeting `VOLUME` the instance-only
/// members inside them.
#[tokio::test]
async fn an_update_refuses_every_member_it_may_not_state() {
    for kind in [Kind::MultiAvailabilityZone, Kind::Custom] {
        let case = format!("every instance-only member at once on {}", kind.label());
        let case = case.as_str();
        let router = emulator();
        let (id, stored) = created_policy(&router, case, kind).await;

        let mut details = kind.replacement("/Schedules/0", json!([good_schedule("daily")]));
        let mut refused: Vec<&str> = Vec::new();
        for row in target_restricted_members() {
            if row.admitted.contains(&CLASS_TARGET)
                || row.parent.starts_with("/Schedules/1")
                || !row.stated_by_a_custom_policy
            {
                continue;
            }
            details = stating(details, row.parent, row.member, &row.value);
            if !refused.contains(&row.member) {
                refused.push(row.member);
            }
        }
        let answer = update(&router, &id, json!({"PolicyDetails": details.clone()})).await;
        if kind.states("/Schedules/0") {
            assert_refused_for_target(case, &answer, CLASS_TARGET, &refused);
        } else {
            assert_refused_for_kind(case, &answer, &custom_policy_only_members_of(&details));
        }
        let after = at(get(&router, &id).await.policy(), "/PolicyDetails");
        assert_eq!(
            after, stored,
            "case {case:?}: a refused update must leave the stored policy as it was, got {after:?}"
        );
    }
}
