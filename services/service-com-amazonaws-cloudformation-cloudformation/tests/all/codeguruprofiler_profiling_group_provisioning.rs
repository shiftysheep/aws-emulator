// SPDX-License-Identifier: CC0-1.0

//! The Amazon CodeGuru Profiler profiling group a stack declares, end to end: the group exists
//! in that service itself under the name the declaration asked for, the values the type publishes
//! are the ones that service reported, deleting the stack takes the group away — and a declared
//! `ComputePlatform` outside the set the type's schema publishes fails the RESOURCE and rolls the
//! stack back rather than being refused at submit.
//!
//! RULE: a resource type AWS publishes is one a template may declare, and a declaration of it is
//! DEPLOYED by calling the service that owns the type — so `Ref` resolves in that service,
//! `Fn::GetAtt` carries what that service reported, and a value the type's schema does not admit
//! is the resource provider's own model-validation failure on the resource, never the
//! `Template format error: Unrecognized resource types` refusal a type CloudFormation does not
//! know is answered with.
//!
//! The rows of the deploy table differ along what the rule generalises over: which compute
//! platform the group profiles (each value `ComputePlatform` publishes, and the declaration that
//! states none at all and takes the documented default), how many tags the declaration gives the
//! group (none, one, two), whether it grants its agent-permissions action group and whether it
//! adds an anomaly-detection notification channel, which published return value the output reads
//! (`Ref`, `Fn::GetAtt Arn`), and how many groups one stack declares.
//!
//! The refusal rows differ along the CLASS of value the schema does not admit: a platform that is
//! no platform at all, one of the published values in the wrong case, and the same value
//! re-spelled. Each is the provider's model-validation diagnostic quoted on the resource that
//! failed, under the `InvalidRequest` class a refused REQUEST falls in, with the stack rolled
//! back and no group of that name anywhere.
//!
//! Everything goes over the wire each service speaks through the router this suite builds — the
//! CloudFormation calls over its awsQuery wire, the CodeGuru Profiler calls over that service's
//! own `restJson1` wire — so what is asserted is what a client that deploys the template and then
//! calls CodeGuru Profiler observes.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, failed_resource_reason, member, quoted_and_class, settled_stack,
    settled_stack_status, stack_event_reasons, xml_text, REGION,
};
use crate::stack_lifecycle::{form_encode, output_value};

/// The resource type under test.
const PROFILING_GROUP: &str = "AWS::CodeGuruProfiler::ProfilingGroup";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for a type AWS publishes — so no row of
/// either table may ever see it.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// Amazon CodeGuru Profiler's signing name, which is also its ARN namespace and its endpoint
/// prefix (that model's `sigv4Name` / `awsService.arnNamespace`).
const CODEGURU_PROFILER: &str = "codeguru-profiler";

/// The two values `ComputePlatform` publishes
/// (`smithy_query(query="shape", shape="ComputePlatform", model_path="services/\
/// service-com-amazonaws-codeguruprofiler-codeguruprofiler/smithy-model/\
/// com-amazonaws-codeguruprofiler-codeguruprofiler.json")`), and the one a group takes when the
/// declaration states none ("If not specified, Default is used").
const DEFAULT_PLATFORM: &str = "Default";
const AWS_LAMBDA_PLATFORM: &str = "AWSLambda";

/// The error code that service answers for a profiling group it does not hold is the modelled 404
/// of `DescribeProfilingGroup`; what a case asserts is that STATUS and the sentence it carries.
const NOT_FOUND_STATUS: u16 = 404;

/// The `HandlerErrorCode` class a provider files a refused REQUEST under, which is what a model
/// validation that rejected the declaration is reported as.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The key a stack of this suite carries its own tag under. CloudFormation propagates it to the
/// resources of types whose provider applies the propagated set; a profiling group's does not,
/// which is what the tag read below pins.
const STACK_TAG_KEY: &str = "sim2real";

/// An SNS topic ARN a declared notification channel points at: `ChannelUri` is documented as "a
/// valid SNS topic arn as a channel uri".
fn topic_arn() -> String {
    format!(
        "arn:aws:sns:{REGION}:{}:profiler-anomalies",
        engine::emulator_account_id()
    )
}

/// The account root, one of the identity forms a resource-based policy may be granted to.
fn account_root() -> String {
    format!("arn:aws:iam::{}:root", engine::emulator_account_id())
}

/// CloudFormation and the service that OWNS the declared type, on ONE engine as
/// `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_codeguruprofiler_codeguruprofiler::EmulatedService::new(engine),
    );
    router
}

/// One CodeGuru Profiler call over the `restJson1` wire its model declares, on the method and URI
/// that operation's own `@http` binding names, signed for that model's own `sigv4Name`.
async fn profiler(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map(ToString::to_string).unwrap_or_default();
    let host = format!("{CODEGURU_PROFILER}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{CODEGURU_PROFILER}/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed CodeGuru Profiler request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// That service's own read of ONE profiling group, by name.
async fn describe_group(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    profiler(router, "GET", &format!("/profilingGroups/{name}"), None).await
}

/// The tags that service holds on one group, by the ARN the stack published — the `@httpLabel` of
/// `GET /tags/{resourceArn}`, escaped as a single path segment the way an SDK sends a non-greedy
/// label.
async fn list_tags(router: &MultiServiceRouter, arn: &str) -> BTreeMap<String, String> {
    let (status, answered) = profiler(
        router,
        "GET",
        &format!("/tags/{}", form_encode(arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListTagsForResource for {arn}, got {status} with {answered}"
    );
    answered
        .get("tags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The resource policy that service holds on one group's agent-permissions action group.
async fn get_policy(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    profiler(
        router,
        "GET",
        &format!("/profilingGroups/{name}/policy"),
        None,
    )
    .await
}

/// The notification configuration that service holds on one group.
async fn get_notification_configuration(
    router: &MultiServiceRouter,
    name: &str,
) -> (u16, Value) {
    profiler(
        router,
        "GET",
        &format!("/profilingGroups/{name}/notificationConfiguration"),
        None,
    )
    .await
}

/// The ARN that service identifies a group of this account and Region by
/// (`arn:aws:codeguru-profiler:<region>:<account>:profilingGroup/<name>`), built from the account
/// the engine mints rather than from a literal.
fn profiling_group_arn(name: &str) -> String {
    format!(
        "arn:aws:{CODEGURU_PROFILER}:{REGION}:{}:profilingGroup/{name}",
        engine::emulator_account_id()
    )
}

/// Submit `template` as `stack_name`, carrying the stack's own tag, and answer the `CreateStack`
/// body: a type AWS publishes is ADMITTED, so this never sees the template-format refusal.
async fn submitted(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = create_stack(
        router,
        stack_name,
        template,
        &[
            member("Tags.member.1.Key", STACK_TAG_KEY),
            member("Tags.member.1.Value", stack_name),
        ],
    )
    .await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — a {PROFILING_GROUP} is a type a \
         template may declare — got {status} with body {body}"
    );
    body
}

/// One declared profiling group as the `Resources` entry a template carries it as.
fn declaration(
    name: &str,
    platform: Option<&str>,
    tags: &[(&str, &str)],
    grants: bool,
    notifies: bool,
) -> Value {
    let mut properties = json!({ "ProfilingGroupName": name });
    if let Some(platform) = platform {
        properties["ComputePlatform"] = Value::from(platform);
    }
    if !tags.is_empty() {
        properties["Tags"] = Value::Array(
            tags.iter()
                .map(|(key, value)| json!({ "Key": key, "Value": value }))
                .collect(),
        );
    }
    if grants {
        properties["AgentPermissions"] = json!({ "Principals": [account_root()] });
    }
    if notifies {
        properties["AnomalyDetectionNotificationConfiguration"] =
            json!({ "Channels": [{ "ChannelUri": topic_arn() }] });
    }
    json!({ "Type": PROFILING_GROUP, "Properties": properties })
}

/// One row of the deploy table.
struct Deploy {
    case: &'static str,
    /// The `ComputePlatform` the declaration states, or `None` for one that states none.
    platform: Option<&'static str>,
    /// The platform that service must then report for the group.
    reported: &'static str,
    /// The tags the declaration gives the group.
    tags: &'static [(&'static str, &'static str)],
    /// Whether the declaration grants its agent-permissions action group.
    grants: bool,
    /// Whether the declaration adds an anomaly-detection notification channel.
    notifies: bool,
    /// How many groups the stack declares.
    groups: usize,
}

/// RULE: a template declaring `AWS::CodeGuruProfiler::ProfilingGroup` is admitted, the group is
/// created in CodeGuru Profiler itself under the declared name, the stack publishes that name as
/// `Ref` and the ARN that service identifies the group by as `Fn::GetAtt Arn`, the group carries
/// exactly the tags the declaration asked for, and `DeleteStack` takes the group away — after
/// which that service's own read of it answers its modelled 404.
#[tokio::test(flavor = "current_thread")]
async fn a_declared_profiling_group_is_created_read_back_and_deleted_in_that_service() {
    let rows = [
        Deploy {
            case: "a group declaring no platform, which takes the documented default",
            platform: None,
            reported: DEFAULT_PLATFORM,
            tags: &[],
            grants: false,
            notifies: false,
            groups: 1,
        },
        Deploy {
            case: "a group on the default platform, carrying one tag",
            platform: Some(DEFAULT_PLATFORM),
            reported: DEFAULT_PLATFORM,
            tags: &[("owner", "profiling")],
            grants: false,
            notifies: false,
            groups: 1,
        },
        Deploy {
            case: "a group on the Lambda platform, carrying two tags and a grant",
            platform: Some(AWS_LAMBDA_PLATFORM),
            reported: AWS_LAMBDA_PLATFORM,
            tags: &[("owner", "profiling"), ("tier", "prod")],
            grants: true,
            notifies: false,
            groups: 1,
        },
        Deploy {
            case: "a group that notifies an anomaly-detection channel",
            platform: Some(DEFAULT_PLATFORM),
            reported: DEFAULT_PLATFORM,
            tags: &[],
            grants: false,
            notifies: true,
            groups: 1,
        },
        Deploy {
            case: "two groups in one stack",
            platform: Some(AWS_LAMBDA_PLATFORM),
            reported: AWS_LAMBDA_PLATFORM,
            tags: &[("owner", "profiling")],
            grants: false,
            notifies: false,
            groups: 2,
        },
    ];
    for (row_index, row) in rows.iter().enumerate() {
        let router = emulator();
        let stack = format!("pg-deploy-{row_index}");
        let names: Vec<String> = (0..row.groups)
            .map(|index| format!("pg-{row_index}-{index}"))
            .collect();
        let mut resources = serde_json::Map::new();
        let mut outputs = serde_json::Map::new();
        for (index, name) in names.iter().enumerate() {
            let logical = format!("Pg{index}");
            resources.insert(
                logical.clone(),
                declaration(name, row.platform, row.tags, row.grants, row.notifies),
            );
            outputs.insert(
                format!("Name{index}"),
                json!({ "Value": { "Ref": logical } }),
            );
            outputs.insert(
                format!("Arn{index}"),
                json!({ "Value": { "Fn::GetAtt": [logical, "Arn"] } }),
            );
        }
        let template = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": resources,
            "Outputs": outputs,
        })
        .to_string();

        submitted(&router, row.case, &stack, &template).await;
        let reached = settled_stack_status(row.case, &router, REGION, &stack).await;
        assert_eq!(
            reached, "CREATE_COMPLETE",
            "case {:?}: expected the create to complete, got {reached} with failure reasons {:?}",
            row.case,
            stack_event_reasons(&router, REGION, &stack).await
        );
        let described = settled_stack(row.case, &router, REGION, &stack).await;

        for (index, name) in names.iter().enumerate() {
            // `Ref` publishes the group's own name, and `Fn::GetAtt Arn` the ARN that service
            // identifies it by.
            let published_name = output_value(&described, &format!("Name{index}"));
            assert_eq!(
                published_name.as_deref(),
                Some(name.as_str()),
                "case {:?}: expected Ref to publish the group's name, got {published_name:?}",
                row.case
            );
            let published_arn = output_value(&described, &format!("Arn{index}"));
            assert_eq!(
                published_arn.as_deref(),
                Some(profiling_group_arn(name).as_str()),
                "case {:?}: expected Fn::GetAtt Arn to publish the group's ARN, got \
                 {published_arn:?}",
                row.case
            );

            // ...and the group really is in that service, reported by its own read.
            let (status, read) = describe_group(&router, name).await;
            assert_eq!(
                status, 200,
                "case {:?}: expected CodeGuru Profiler to hold {name}, got {status} with {read}",
                row.case
            );
            assert_eq!(
                read.get("name").and_then(Value::as_str),
                Some(name.as_str()),
                "case {:?}: expected the read to name {name}, got {read}",
                row.case
            );
            assert_eq!(
                read.get("computePlatform").and_then(Value::as_str),
                Some(row.reported),
                "case {:?}: expected computePlatform {:?}, got {read}",
                row.case,
                row.reported
            );
            assert_eq!(
                read.get("arn").and_then(Value::as_str),
                published_arn.as_deref(),
                "case {:?}: expected the read's ARN to be the one the stack published, got {read}",
                row.case
            );

            // The tags are the declaration's own: this type's provider carries no propagated
            // tag, so the stack-level key is not among them.
            let held = list_tags(&router, &profiling_group_arn(name)).await;
            let expected: BTreeMap<String, String> = row
                .tags
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect();
            assert_eq!(
                held, expected,
                "case {:?}: expected the declaration's own tags on {name}, got {held:?}",
                row.case
            );
            assert!(
                !held.contains_key(STACK_TAG_KEY),
                "case {:?}: expected no stack-level tag on {name}, got {held:?}",
                row.case
            );

            // A declared grant and a declared channel are resources OF the group in that
            // service, so each is read back there rather than reported by the stack. A group
            // nobody granted anything to has no policy, which that read reports as an answer
            // carrying no document at all.
            let (policy_status, policy) = get_policy(&router, name).await;
            assert_eq!(
                policy_status, 200,
                "case {:?}: expected GetPolicy to answer for {name}, got {policy_status} with \
                 {policy}",
                row.case
            );
            let document = policy.get("policy").and_then(Value::as_str);
            if row.grants {
                assert!(
                    document.is_some_and(|document| document.contains(&account_root())),
                    "case {:?}: expected the granted principal in {name}'s policy, got {policy}",
                    row.case
                );
            } else {
                assert_eq!(
                    document, None,
                    "case {:?}: expected no policy on {name}, got {policy}",
                    row.case
                );
            }
            let (_, configuration) = get_notification_configuration(&router, name).await;
            let channels = configuration
                .get("notificationConfiguration")
                .and_then(|held| held.get("channels"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                channels.len(),
                usize::from(row.notifies),
                "case {:?}: expected {} channel(s) on {name}, got {configuration}",
                row.case,
                usize::from(row.notifies)
            );
            if row.notifies {
                assert_eq!(
                    channels[0].get("uri").and_then(Value::as_str),
                    Some(topic_arn().as_str()),
                    "case {:?}: expected the declared channel uri on {name}, got {configuration}",
                    row.case
                );
            }
        }

        // Deleting the stack takes the group away: that service's own read then answers its
        // modelled 404, naming the group it could not find.
        let (delete_status, delete_body) =
            call(&router, "DeleteStack", &[member("StackName", &stack)]).await;
        assert_eq!(
            delete_status, 200,
            "case {:?}: expected HTTP 200 from DeleteStack, got {delete_status} with \
             {delete_body}",
            row.case
        );
        let deleted = settled_stack(row.case, &router, REGION, &stack).await;
        let reported = xml_text(&deleted, "StackStatus").unwrap_or_default();
        assert!(
            reported.is_empty() || reported == "DELETE_COMPLETE",
            "case {:?}: expected the delete to complete, got {reported:?}",
            row.case
        );
        for name in &names {
            let (status, gone) = describe_group(&router, name).await;
            assert_eq!(
                status, NOT_FOUND_STATUS,
                "case {:?}: expected {name} to be gone, got {status} with {gone}",
                row.case
            );
            assert_eq!(
                gone.get("message").and_then(Value::as_str),
                Some(
                    format!(
                        "CodeGuru Profiler can\u{2019}t complete the operation because {name} was \
                         not found."
                    )
                    .as_str()
                ),
                "case {:?}: expected that service's own absence sentence for {name}, got {gone}",
                row.case
            );
        }
    }
}

/// RULE: a declared `ComputePlatform` outside the set the type's schema publishes is ACCEPTED by
/// `CreateStack` and fails the RESOURCE — the provider validates the model it was handed before
/// it calls anybody — so the single `CREATE_FAILED` event for the declaration carries the schema
/// validator's own diagnostic under the `InvalidRequest` class, the stack ends
/// `ROLLBACK_COMPLETE`, and no group of that name exists in that service at all.
#[tokio::test(flavor = "current_thread")]
async fn a_platform_outside_the_published_set_fails_the_resource_and_rolls_the_stack_back() {
    let rows = [
        ("a platform that is no platform at all", "NotAPlatform"),
        ("a published value in the wrong case", "default"),
        ("a published value re-spelled", "AWS_LAMBDA"),
    ];
    for (row_index, (case, platform)) in rows.iter().enumerate() {
        let router = emulator();
        let stack = format!("pg-bad-{row_index}");
        let name = format!("pg-bad-group-{row_index}");
        let template = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": {
                "Pg": declaration(&name, Some(platform), &[("sim2real-pg", &name)], false, false),
            },
        })
        .to_string();

        // The SUBMIT is accepted: the type is one AWS publishes, whatever value the declaration
        // states for one of its properties.
        submitted(&router, case, &stack, &template).await;

        let reached = settled_stack_status(case, &router, REGION, &stack).await;
        assert_eq!(
            reached, "ROLLBACK_COMPLETE",
            "case {case:?}: expected the stack to roll back, got {reached} with failure reasons \
             {:?}",
            stack_event_reasons(&router, REGION, &stack).await
        );

        let reason =
            failed_resource_reason(case, &router, REGION, &stack, "Pg", "CREATE_FAILED").await;
        let (quoted, class) = quoted_and_class(case, &reason);
        assert_eq!(
            quoted,
            "Model validation failed (#/ComputePlatform: #: only 1 subschema matches out of 2)\n\
             #/ComputePlatform: failed validation constraint for keyword [enum] \
             (#/ComputePlatform)",
            "case {case:?}: expected the schema validator's own diagnostic, got {reason:?}"
        );
        assert_eq!(
            class, INVALID_REQUEST,
            "case {case:?}: expected the class a refused request falls in, got {reason:?}"
        );
        // The diagnostic names the property's location and the keyword it broke, and nothing of
        // the value that broke it.
        assert!(
            !quoted.contains(platform),
            "case {case:?}: expected the validator's sentence to carry no request value, got \
             {quoted:?}"
        );

        // Nothing was asked of the owning service, so no group of that name is there.
        let (status, answered) = describe_group(&router, &name).await;
        assert_eq!(
            status, NOT_FOUND_STATUS,
            "case {case:?}: expected no profiling group named {name}, got {status} with \
             {answered}"
        );
        assert_eq!(
            answered.get("message").and_then(Value::as_str),
            Some(
                format!(
                    "CodeGuru Profiler can\u{2019}t complete the operation because {name} was not \
                     found."
                )
                .as_str()
            ),
            "case {case:?}: expected that service's own absence sentence, got {answered}"
        );
    }
}
