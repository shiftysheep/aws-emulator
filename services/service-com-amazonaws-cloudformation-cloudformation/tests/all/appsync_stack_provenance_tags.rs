// SPDX-License-Identifier: CC0-1.0

//! The three records CloudFormation keeps about an `AWS::AppSync::*` resource it provisioned,
//! read back through AWS AppSync's own tagging surface — end to end over the awsQuery and
//! `restJson1` wires.
//!
//! RULE: CloudFormation records the stack it provisioned a resource for, that stack's id and the
//! resource's logical id in it as tags ON THE RESOURCE, and those three keys sit in the namespace
//! AWS reserves for itself — so the reservation is a rule about WHO states a key, not about the
//! key alone: a service that tells an in-process provisioning call from a client's request
//! refuses the namespace to the client and admits it on that path, and the resource a stack
//! created therefore reports CloudFormation's own three records beside the tags its declaration
//! and its stack asked for. A client may neither set nor remove one of them, on any call of that
//! service's tagging surface, and an in-place update leaves them exactly where they are.
//!
//! The rows differ along what the rule generalises over: which taggable AppSync type the stack
//! declares (a GraphQL API, an Event API, a channel namespace on one), whether the declaration
//! states `Tags` of its own at all, and the logical id each resource is recorded under. The
//! second test is the other half of the rule, over the two calls a client can reach for a
//! reserved key with — setting one and removing one.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::appsync_api_tags_reconciled_by_an_update::{
    appsync, declared_tags, event_config, held_tags, output, outputs_of,
};
use crate::harness::{
    call, create_stack, member, router, settled_stack, xml_text, REGION,
};
use crate::lambda_function_stack_tags::{percent_encoded, tag_members};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The three tags CloudFormation records about a resource it provisioned. Source:
/// `state::provisioning::{STACK_NAME_TAG, STACK_ID_TAG, LOGICAL_ID_TAG}`.
const STACK_NAME_TAG: &str = "aws:cloudformation:stack-name";
const STACK_ID_TAG: &str = "aws:cloudformation:stack-id";
const LOGICAL_ID_TAG: &str = "aws:cloudformation:logical-id";

/// AppSync's fixed refusal text for a tag key a CALLER may not set, which names the prefix and
/// the comparison and nothing of the request. Source:
/// `service_com_amazonaws_appsync_awsdeepdishcontrolplaneservice::state::RESERVED_TAG_KEY_MESSAGE`.
const RESERVED_TAG_KEY_MESSAGE: &str =
    "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)";

/// The logical ids the template declares its resources under, which are what the third record
/// carries for each of them.
const GRAPHQL_API: &str = "Graph";
const EVENT_API: &str = "Events";
const NAMESPACE: &str = "Ns";

/// The channel namespace the Event API carries, whose name is fixed when it is made.
const NAMESPACE_NAME: &str = "default";

/// The stack both tests deploy, and the tags it is created with.
const STACK: &str = "appsync-stack-provenance";
const STACK_TAGS: &[(&str, &str)] = &[("owner-team", "platform")];

/// The declaration's own `Tags`, which only two of the three resources state: the Event API
/// states none at all, so what it carries is the stack's tags and CloudFormation's own records.
const GRAPHQL_TAGS: &[(&str, &str)] = &[("tier", "gold")];
const NAMESPACE_TAGS: &[(&str, &str)] = &[("ns-tag", "v1")];

/// The template: a GraphQL API with tags of its own, an Event API with none, and a channel
/// namespace on that Event API with tags of its own.
fn template(graphql_tags: &[(&str, &str)]) -> String {
    let mut graph = json!({
        "Name": "stack-provenance-graph",
        "AuthenticationType": "API_KEY"
    });
    graph["Tags"] = declared_tags(graphql_tags);
    json!({
        "Resources": {
            GRAPHQL_API: { "Type": "AWS::AppSync::GraphQLApi", "Properties": graph },
            EVENT_API: {
                "Type": "AWS::AppSync::Api",
                "Properties": {
                    "Name": "stack-provenance-events",
                    "EventConfig": event_config()
                }
            },
            NAMESPACE: {
                "Type": "AWS::AppSync::ChannelNamespace",
                "Properties": {
                    "ApiId": { "Fn::GetAtt": [EVENT_API, "ApiId"] },
                    "Name": NAMESPACE_NAME,
                    "Tags": declared_tags(NAMESPACE_TAGS)
                }
            }
        },
        "Outputs": {
            "GraphArnOut": { "Value": { "Ref": GRAPHQL_API } },
            "EventArnOut": { "Value": { "Fn::GetAtt": [EVENT_API, "ApiArn"] } },
            "NamespaceArnOut": { "Value": { "Ref": NAMESPACE } }
        }
    })
    .to_string()
}

/// The tag set a resource must end up carrying: what its declaration states, what the stack
/// states, and the three records CloudFormation keeps about it.
fn expected_tags(
    declared: &[(&str, &str)],
    logical_id: &str,
    stack_id: &str,
) -> BTreeMap<String, String> {
    let mut expected: BTreeMap<String, String> = BTreeMap::new();
    for (key, value) in STACK_TAGS.iter().chain(declared) {
        expected.insert((*key).to_string(), (*value).to_string());
    }
    expected.insert(STACK_NAME_TAG.to_string(), STACK.to_string());
    expected.insert(STACK_ID_TAG.to_string(), stack_id.to_string());
    expected.insert(LOGICAL_ID_TAG.to_string(), logical_id.to_string());
    expected
}

/// Deploy the stack and answer its settled `DescribeStacks` body.
async fn deployed(case: &str, router: &MultiServiceRouter, graphql_tags: &[(&str, &str)]) -> String {
    let (code, body) = create_stack(
        router,
        STACK,
        &template(graphql_tags),
        &tag_members(STACK_TAGS),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {body}"
    );
    let described = settled_stack(case, router, REGION, STACK).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the stack to deploy, got {settled:?} ({described})"
    );
    described
}

/// `appsync:TagResource`: the status and body of a CLIENT's own write of `tags` onto `arn`.
async fn tag_resource(
    router: &MultiServiceRouter,
    arn: &str,
    tags: &[(&str, &str)],
) -> (u16, Value) {
    let body = json!({
        "tags": tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), Value::String((*value).to_string())))
            .collect::<Map<String, Value>>()
    });
    appsync(
        router,
        "POST",
        &format!("/v1/tags/{}", percent_encoded(arn)),
        Some(&body),
    )
    .await
}

/// `appsync:UntagResource`: the status and body of a CLIENT's own removal of `keys` from `arn`.
async fn untag_resource(router: &MultiServiceRouter, arn: &str, keys: &[&str]) -> (u16, Value) {
    let query = keys
        .iter()
        .map(|key| format!("tagKeys={}", percent_encoded(key)))
        .collect::<Vec<String>>()
        .join("&");
    appsync(
        router,
        "DELETE",
        &format!("/v1/tags/{}?{query}", percent_encoded(arn)),
        None,
    )
    .await
}

/// One resource of the deployed stack: the output its ARN is published as, the logical id
/// CloudFormation records for it, and the tags its own declaration states.
struct Provisioned {
    output: &'static str,
    logical_id: &'static str,
    declared: &'static [(&'static str, &'static str)],
}

/// THE RULE: every taggable AppSync resource a stack provisions carries CloudFormation's own
/// three records beside the tags its declaration and its stack state, and an in-place update
/// leaves those three exactly where they are.
#[tokio::test]
async fn the_records_cloudformation_keeps_reach_every_appsync_resource_a_stack_provisions() {
    let case = "a GraphQL API, an Event API and a channel namespace in one stack";
    let router = router();
    let described = deployed(case, &router, GRAPHQL_TAGS).await;
    let stack_id = xml_text(&described, "StackId").unwrap_or_default();
    assert!(
        !stack_id.is_empty(),
        "case {case:?}: expected the stack's own id, got {described}"
    );
    let outputs = outputs_of(case, &described);

    let resources: &[Provisioned] = &[
        Provisioned {
            output: "GraphArnOut",
            logical_id: GRAPHQL_API,
            declared: GRAPHQL_TAGS,
        },
        Provisioned {
            output: "EventArnOut",
            logical_id: EVENT_API,
            declared: &[],
        },
        Provisioned {
            output: "NamespaceArnOut",
            logical_id: NAMESPACE,
            declared: NAMESPACE_TAGS,
        },
    ];
    for resource in resources {
        let Provisioned {
            output: key,
            logical_id,
            declared,
        } = resource;
        let arn = output(&outputs, key, case);
        let held = held_tags(&router, case, &arn).await;
        let expected = expected_tags(declared, logical_id, &stack_id);
        assert_eq!(
            held, expected,
            "case {case:?}: expected {logical_id} ({arn:?}) to carry {expected:?}, got {held:?}"
        );
    }

    // An IN-PLACE update re-values a declared tag; the three records are CloudFormation's own
    // and are still in force afterwards.
    let revised = template(&[("tier", "silver")]);
    let mut members = vec![
        member("StackName", STACK),
        member("TemplateBody", &revised),
    ];
    members.extend(tag_members(STACK_TAGS));
    let (code, body) = call(&router, "UpdateStack", &members).await;
    assert_eq!(
        code, 200,
        "case {case:?}: UpdateStack must answer 200, got {code} {body}"
    );
    let described = settled_stack(case, &router, REGION, STACK).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the update to complete, got {settled:?} ({described})"
    );
    let arn = output(&outputs_of(case, &described), "GraphArnOut", case);
    let held = held_tags(&router, case, &arn).await;
    let expected = expected_tags(&[("tier", "silver")], GRAPHQL_API, &stack_id);
    assert_eq!(
        held, expected,
        "case {case:?}: expected the update to keep CloudFormation's own records, got {held:?}"
    );
}

/// THE OTHER HALF: a CLIENT may neither set nor remove a key in that namespace, whichever call
/// of the tagging surface it reaches for one with — and the records the stack put there survive
/// the attempt.
#[tokio::test]
async fn a_client_may_neither_set_nor_remove_one_of_those_records() {
    let case = "a client reaching for the namespace AWS reserves";
    let router = router();
    let described = deployed(case, &router, GRAPHQL_TAGS).await;
    let stack_id = xml_text(&described, "StackId").unwrap_or_default();
    let arn = output(&outputs_of(case, &described), "GraphArnOut", case);

    // (what the client asks for, the answer it takes)
    let (code, answered) = tag_resource(&router, &arn, &[(STACK_NAME_TAG, "forged")]).await;
    assert_eq!(
        (code, answered.get("message").and_then(Value::as_str)),
        (400, Some(RESERVED_TAG_KEY_MESSAGE)),
        "case {case:?}: expected a client's write of a reserved key to be refused, got {code} \
         {answered}"
    );
    let (code, answered) = untag_resource(&router, &arn, &[LOGICAL_ID_TAG]).await;
    assert_eq!(
        (code, answered.get("message").and_then(Value::as_str)),
        (400, Some(RESERVED_TAG_KEY_MESSAGE)),
        "case {case:?}: expected a client's removal of a reserved key to be refused, got {code} \
         {answered}"
    );

    // A key of the client's OWN is accepted on the same ARN, so what was refused is the
    // namespace and not the call.
    let (code, answered) = tag_resource(&router, &arn, &[("set-out-of-band", "kept")]).await;
    assert!(
        (200..300).contains(&code),
        "case {case:?}: expected a client's own key to be accepted, got {code} {answered}"
    );

    // ...and CloudFormation's own records are exactly as the deployment left them.
    let held = held_tags(&router, case, &arn).await;
    let mut expected = expected_tags(GRAPHQL_TAGS, GRAPHQL_API, &stack_id);
    expected.insert("set-out-of-band".to_string(), "kept".to_string());
    assert_eq!(
        held, expected,
        "case {case:?}: expected the refused calls to leave the tag set alone, got {held:?}"
    );
}
