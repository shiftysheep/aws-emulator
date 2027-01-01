// SPDX-License-Identifier: CC0-1.0

//! The TAGS a stack's `AWS::Events::Rule` carries.
//!
//! RULE under test: **a resource a stack creates carries the tags its own declaration states
//! beside the stack-level tags CloudFormation propagates to it, applied through the OWNING
//! service's own tagging — the tag member its create call publishes, and that service's
//! tagging calls for a resource that already exists — so that service's own tag read on the
//! handle the stack publishes answers with them.** For a rule that is `PutRule$Tags` on the
//! create, and Amazon EventBridge's `TagResource`/`UntagResource` on a later deployment, since
//! that member "is ignored" for a rule that already exists. A key the declaration and the
//! stack both state keeps the declaration's value, the declaration being the more specific
//! statement about that one resource.
//!
//! The rows differ along what the rule generalises over: whether the declaration states tags
//! at all, whether the stack does, whether the two state one key differently, how many keys
//! each states, and the form the template writes a value in. The second test takes the other
//! half — a deployment that re-values one key, adds one and drops one.
//!
//! Two services have to agree for the rule to hold (CloudFormation decides the tag set, Amazon
//! EventBridge holds the rule and answers for its tags), so EventBridge is mounted beside
//! CloudFormation on the one engine, the way the other suites of this target that deploy
//! another service's resource do: the suite belongs to the crate whose provisioning catalogue
//! decides the set.
//!
//! Nothing here waits out a span: every stack is polled by this target's own shared waiter
//! until it rests in a terminal status or a generous deadline passes.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery caller, its member pair and the stack waiter this target already has, rather
// than a second copy carried here.
use crate::harness::{call_in, member, settled_stack_status};

/// The Region every request below is signed for, and so the Region of every ARN minted for it.
const REGION: &str = "us-east-1";

/// The `StackStatus` a completed create and a completed update rest in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
///
/// Shared with the suite that drives an `AWS::Events::Archive` through a failed update
/// (`rollback_of_a_resource_its_service_no_longer_holds`), which needs exactly this pair: one
/// spelling of the mounting, so the two cannot drift in which services are there.
pub(crate) fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(engine),
    );
    router
}

/// Call one Amazon EventBridge operation over its awsJson1_1 wire (`sigv4Name: events`,
/// service shape `AWSEvents`). The CloudFormation half of the suite goes through this
/// target's own awsQuery caller ([`call_in`]); only this service's envelope is built here,
/// with the same credential scope that caller signs with — the scope is what routes the
/// request and what the handler reads its Region from, and the signature is never checked,
/// since this router runs with request authentication off.
///
/// Shared with the suite that reads an archive back from that service
/// (`rollback_of_a_resource_its_service_no_longer_holds`), for the reason [`build_router`] is.
pub(crate) async fn events(
    router: &MultiServiceRouter,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("events.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/events/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// The ARN EventBridge itself holds for the rule `name` — the handle its tagging calls address
/// a rule by, taken from that service's own read rather than rebuilt here.
async fn rule_arn(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, rule) = events(router, "DescribeRule", &json!({ "Name": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeRule must answer 200 for {name}, got {status} {rule}"
    );
    rule.get("Arn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: DescribeRule reported no Arn for {name}: {rule}"))
        .to_string()
}

/// The tag set EventBridge holds on the resource `arn` names, as the key/value map a client
/// reads it as.
async fn held_tags(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> BTreeMap<String, String> {
    let (status, read) = events(
        router,
        "ListTagsForResource",
        &json!({ "ResourceARN": arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTagsForResource must answer 200 for {arn}, got {status} {read}"
    );
    read.get("Tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| {
                    Some((
                        tag.get("Key").and_then(Value::as_str)?.to_string(),
                        tag.get("Value").and_then(Value::as_str)?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What the set a rule carries has to be, against the pairs the case expects: every expected
/// pair is on the rule with that value, and no key of the CALLER's own namespace beyond them.
/// A key in AWS's reserved `aws:` namespace is AWS's own record about the resource rather than
/// part of what was asked for, so it is counted neither way.
fn assert_carried_tags(case: &str, held: &BTreeMap<String, String>, expected: &[(&str, &str)]) {
    for (key, value) in expected {
        let carried = held.get(*key).map(String::as_str);
        assert_eq!(
            carried,
            Some(*value),
            "case {case:?}: expected the rule to carry {key}={value}, got {carried:?} in {held:?}"
        );
    }
    let unexpected: Vec<&String> = held
        .keys()
        .filter(|key| !key.starts_with("aws:"))
        .filter(|key| !expected.iter().any(|(wanted, _)| *wanted == key.as_str()))
        .collect();
    assert!(
        unexpected.is_empty(),
        "case {case:?}: expected no tag beyond {expected:?} on the rule, got {unexpected:?} in \
         {held:?}"
    );
}

/// A template whose one resource is an `AWS::Events::Rule` named `rule_name`, carrying `tags`
/// as its own `Tags` property where the case states one.
fn tagged_rule_template(rule_name: &str, tags: Option<&Value>) -> String {
    let mut properties = json!({
        "Name": rule_name,
        "ScheduleExpression": "rate(5 minutes)",
        "State": "ENABLED"
    });
    if let Some(tags) = tags {
        properties["Tags"] = tags.clone();
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Rule": { "Type": "AWS::Events::Rule", "Properties": properties }
        }
    })
    .to_string()
}

/// One stack operation's own `Tags`, as the awsQuery members that operation takes them under.
fn stack_tag_members(tags: &[(&str, &str)]) -> Vec<(String, String)> {
    tags.iter()
        .enumerate()
        .flat_map(|(index, (key, value))| {
            let position = index + 1;
            [
                member(&format!("Tags.member.{position}.Key"), key),
                member(&format!("Tags.member.{position}.Value"), value),
            ]
        })
        .collect()
}

/// Deploy or re-deploy `template` as `stack` through `action`, with `stack_tags` as the stack
/// operation's own tags, and assert it settles `expected`.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    stack: &str,
    template: &str,
    stack_tags: &[(&str, &str)],
    expected: &str,
) {
    let mut members = vec![
        member("StackName", stack),
        member("TemplateBody", template),
    ];
    members.extend(stack_tag_members(stack_tags));
    let (status, answered) = call_in(router, REGION, action, &members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must answer 200, got {status} {answered}"
    );
    // Waited for by LOOKING again until the stack rests in a status that is no operation in
    // flight — this target's own waiter, under its own generous deadline, so nothing here
    // turns on how fast the host ran.
    let settled = settled_stack_status(case, router, REGION, stack).await;
    assert_eq!(
        settled, expected,
        "case {case:?}: expected {action} to settle {expected}, got {settled:?}"
    );
}

/// One row of the table: what the template and the stack operation state about one rule's
/// tags, and the tags the rule must then carry.
struct Row {
    case: &'static str,
    /// The stack's name, which is also the name its template declares for the rule.
    name: &'static str,
    /// The `Tags` the declaration states, in the `[{Key, Value}]` spelling the type publishes
    /// — `None` for a declaration that states none.
    declared: Option<Value>,
    /// The stack operation's own tags.
    stack_tags: &'static [(&'static str, &'static str)],
    /// The tags the rule carries once the stack has created it.
    expected: &'static [(&'static str, &'static str)],
}

#[tokio::test]
async fn a_stacks_rule_carries_its_declared_and_the_stacks_own_tags() {
    let rows = [
        Row {
            case: "a rule declaring two tags of its own under a tagged stack",
            name: "events-rule-tags-declared",
            declared: Some(json!([
                { "Key": "team", "Value": "payments" },
                { "Key": "tier", "Value": "gold" }
            ])),
            stack_tags: &[("owner", "platform")],
            expected: &[("team", "payments"), ("tier", "gold"), ("owner", "platform")],
        },
        Row {
            case: "a key the declaration and the stack both state",
            name: "events-rule-tags-overlap",
            declared: Some(json!([{ "Key": "team", "Value": "payments" }])),
            stack_tags: &[("team", "platform"), ("cost-centre", "42")],
            // The declaration is the more specific statement about this one resource, so its
            // value is the one the rule carries.
            expected: &[("team", "payments"), ("cost-centre", "42")],
        },
        Row {
            case: "a rule declaring no tags at all under a tagged stack",
            name: "events-rule-tags-propagated",
            declared: None,
            stack_tags: &[("owner", "platform")],
            expected: &[("owner", "platform")],
        },
        Row {
            case: "a tag value the template writes as a number",
            name: "events-rule-tags-number",
            declared: Some(json!([{ "Key": "attempts", "Value": 3 }])),
            stack_tags: &[],
            // A tag value is a string on every wire that takes one, so the number the template
            // wrote reaches EventBridge as its text.
            expected: &[("attempts", "3")],
        },
        Row {
            case: "neither the declaration nor the stack states a tag",
            name: "events-rule-tags-none",
            declared: None,
            stack_tags: &[],
            expected: &[],
        },
    ];

    for row in &rows {
        let router = build_router();
        deployed(
            &router,
            row.case,
            "CreateStack",
            row.name,
            &tagged_rule_template(row.name, row.declared.as_ref()),
            row.stack_tags,
            CREATE_COMPLETE,
        )
        .await;
        let arn = rule_arn(&router, row.case, row.name).await;
        let held = held_tags(&router, row.case, &arn).await;
        assert_carried_tags(row.case, &held, row.expected);
    }
}

#[tokio::test]
async fn an_update_brings_the_rules_tags_to_the_set_it_now_states() {
    let case = "a deployment that re-values one tag, adds one and drops one";
    let name = "events-rule-retag";
    let router = build_router();

    deployed(
        &router,
        case,
        "CreateStack",
        name,
        &tagged_rule_template(
            name,
            Some(&json!([
                { "Key": "team", "Value": "payments" },
                { "Key": "tier", "Value": "gold" }
            ])),
        ),
        &[("owner", "platform")],
        CREATE_COMPLETE,
    )
    .await;
    let arn = rule_arn(&router, case, name).await;
    let held = held_tags(&router, case, &arn).await;
    assert_carried_tags(
        case,
        &held,
        &[("team", "payments"), ("tier", "gold"), ("owner", "platform")],
    );

    deployed(
        &router,
        case,
        "UpdateStack",
        name,
        &tagged_rule_template(name, Some(&json!([{ "Key": "team", "Value": "billing" }]))),
        &[("owner", "platform"), ("stage", "live")],
        UPDATE_COMPLETE,
    )
    .await;
    let held = held_tags(&router, case, &arn).await;
    assert_carried_tags(
        case,
        &held,
        &[("team", "billing"), ("owner", "platform"), ("stage", "live")],
    );
}
