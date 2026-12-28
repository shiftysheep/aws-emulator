// SPDX-License-Identifier: CC0-1.0

//! The tags an `AWS::BedrockAgentCore::ConfigurationBundle` a CloudFormation stack created
//! carries, read through the Amazon Bedrock AgentCore control plane that owns it.
//!
//! The rule under test: **a resource whose type does not take CloudFormation's own system
//! tags carries exactly the tags that were ASKED for — the declaration's own tag property
//! and the stack-level tags CreateStack propagates — and nothing else**, so the three records
//! CloudFormation keeps about a resource's place in a stack (`aws:cloudformation:stack-name`,
//! `aws:cloudformation:stack-id`, `aws:cloudformation:logical-id`) are not among the keys the
//! owning service answers for the handle the stack published. Two crates have to agree for
//! the rule to hold (CloudFormation makes the create, the AgentCore control plane answers the
//! tag read), so the suite lives here: a crate-local test can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over: which tag SOURCES a bundle's set
//! comes from — the declaration's own property, the stack's propagated tags, both, or neither
//! — and how many keys each carries.
//!
//! A consequence the last test pins: because the set a client reads is the set a client can
//! write, an untag/retag cycle that reproduces the read set is accepted and leaves the same
//! set behind. A key in AWS's reserved namespace could not be written back by a caller.
//!
//! Nothing here waits a fixed time for a stack: a deployment's own transitions are
//! clock-owed, so every wait polls the condition it is waiting for until it holds or a
//! generous deadline passes ([`settled_stack`]).

use std::collections::BTreeMap;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_agentcore_wire::{
    agentcore, build_router, cloudformation, settled_stack,
};
use crate::query_wire::{form_encode, opt_element, outputs_of};

/// The three records CloudFormation keeps about a resource's place in a stack. Source: the
/// reserved `aws:cloudformation:` tag keys CloudFormation's own documentation names (this
/// emulator's reading of them is `crate::state::provisioning`'s in the CloudFormation crate).
const STACK_PROVENANCE_TAGS: &[&str] = &[
    "aws:cloudformation:stack-name",
    "aws:cloudformation:stack-id",
    "aws:cloudformation:logical-id",
];

/// Deploy a stack whose one resource is a configuration bundle declaring `declared` as its
/// `Tags`, with `stack_tags` propagated by `CreateStack`, and answer the bundle ARN it
/// published.
async fn deployed_bundle_arn(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    bundle_name: &str,
    declared: &[(&str, &str)],
    stack_tags: &[(&str, &str)],
) -> String {
    let mut properties = json!({
        "BundleName": bundle_name,
        "Description": "deployed by a CloudFormation stack",
        "Components": {"AgentModel": {"Configuration": {"model": "a-model"}}}
    });
    if !declared.is_empty() {
        properties["Tags"] = declared
            .iter()
            .map(|(key, value)| json!({"Key": key, "Value": value}))
            .collect();
    }
    let template = json!({
        "Resources": {"Bundle": {
            "Type": "AWS::BedrockAgentCore::ConfigurationBundle",
            "Properties": properties
        }},
        "Outputs": {"BundleArn": {"Value": {"Fn::GetAtt": ["Bundle", "BundleArn"]}}}
    })
    .to_string();

    let mut members = vec![
        ("StackName".to_string(), stack_name.to_string()),
        ("TemplateBody".to_string(), template),
    ];
    for (index, (key, value)) in stack_tags.iter().enumerate() {
        let position = index + 1;
        members.push((format!("Tags.member.{position}.Key"), (*key).to_string()));
        members.push((format!("Tags.member.{position}.Value"), (*value).to_string()));
    }
    let (status, body) = cloudformation(router, "CreateStack", &members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );

    let settled = settled_stack(router, case, stack_name).await;
    if opt_element(&settled, "StackStatus").as_deref() != Some("CREATE_COMPLETE") {
        let (_, events) = cloudformation(
            router,
            "DescribeStackEvents",
            &[("StackName".to_string(), stack_name.to_string())],
        )
        .await;
        panic!("case {case:?}: expected the stack to complete, got {settled} with {events}");
    }
    outputs_of(&settled)
        .get("BundleArn")
        .unwrap_or_else(|| panic!("case {case:?}: no BundleArn output in {settled}"))
        .clone()
}

/// The tag set the control plane answers for `bundle_arn`, as a map.
async fn bundle_tags(
    router: &MultiServiceRouter,
    case: &str,
    bundle_arn: &str,
) -> BTreeMap<String, String> {
    let (status, answer) = agentcore(
        router,
        "GET",
        &format!("/tags/{}", form_encode(bundle_arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListTagsForResource to answer the bundle the stack published, \
         got {status} with {answer}"
    );
    answer["tags"]
        .as_object()
        .map(|held| {
            held.iter()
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

/// One row: which tag sources the bundle's set comes from.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    bundle_name: &'static str,
    /// The declaration's own `Tags` property.
    declared: &'static [(&'static str, &'static str)],
    /// The tags `CreateStack` propagates to every resource of the stack.
    stack_tags: &'static [(&'static str, &'static str)],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a declared tag and a propagated stack tag",
            stack_name: "agentcore-bundle-tags-both",
            bundle_name: "bundleTagsBoth",
            declared: &[("sim2real-bundle", "the declared value")],
            stack_tags: &[("sim2real", "the stack value")],
        },
        Row {
            case: "a declared tag alone",
            stack_name: "agentcore-bundle-tags-declared",
            bundle_name: "bundleTagsDeclared",
            declared: &[("owner", "platform"), ("tier", "gold")],
            stack_tags: &[],
        },
        Row {
            case: "propagated stack tags alone",
            stack_name: "agentcore-bundle-tags-propagated",
            bundle_name: "bundleTagsPropagated",
            declared: &[],
            stack_tags: &[("cost.centre/team-1", "accounts"), ("env", "test")],
        },
        Row {
            case: "no tag asked for at all",
            stack_name: "agentcore-bundle-tags-none",
            bundle_name: "bundleTagsNone",
            declared: &[],
            stack_tags: &[],
        },
    ]
}

#[tokio::test]
async fn a_stack_created_bundle_carries_exactly_the_tags_asked_for() {
    for row in rows() {
        let router = build_router();
        let case = row.case;
        let bundle_arn = deployed_bundle_arn(
            &router,
            case,
            row.stack_name,
            row.bundle_name,
            row.declared,
            row.stack_tags,
        )
        .await;
        let held = bundle_tags(&router, case, &bundle_arn).await;

        let expected: BTreeMap<String, String> = row
            .declared
            .iter()
            .chain(row.stack_tags)
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            held, expected,
            "case {case:?}: expected the bundle to carry exactly the tags asked for, got {held:?}"
        );
        for key in STACK_PROVENANCE_TAGS {
            assert!(
                !held.contains_key(*key),
                "case {case:?}: expected no {key} record on the bundle, got {held:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_bundles_tag_set_round_trips_through_untag_and_tag() {
    let router = build_router();
    let case = "the set a client reads is the set a client can write back";
    let declared = [("sim2real-bundle", "the declared value")];
    let stack_tags = [("sim2real", "the stack value")];
    let bundle_arn = deployed_bundle_arn(
        &router,
        case,
        "agentcore-bundle-tags-round-trip",
        "bundleTagsRoundTrip",
        &declared,
        &stack_tags,
    )
    .await;

    let held = bundle_tags(&router, case, &bundle_arn).await;
    assert!(
        !held.is_empty(),
        "case {case:?}: expected the bundle to carry the tags asked for, got {held:?}"
    );

    // Every key the read reported, removed...
    let encoded = form_encode(&bundle_arn);
    let keys: Vec<String> = held.keys().cloned().collect();
    let (status, answer) = agentcore(
        &router,
        "DELETE",
        &format!(
            "/tags/{encoded}?tagKeys={}",
            keys.iter()
                .map(|key| form_encode(key))
                .collect::<Vec<_>>()
                .join("&tagKeys=")
        ),
        None,
    )
    .await;
    assert_eq!(
        status, 204,
        "case {case:?}: expected UntagResource to accept the keys the read reported, got \
         {status} with {answer}"
    );
    let emptied = bundle_tags(&router, case, &bundle_arn).await;
    assert!(
        emptied.is_empty(),
        "case {case:?}: expected the untagged bundle to carry nothing, got {emptied:?}"
    );

    // ...and written back, which reproduces exactly the set the read reported.
    let (status, answer) = agentcore(
        &router,
        "POST",
        &format!("/tags/{encoded}"),
        Some(json!({"tags": held})),
    )
    .await;
    assert_eq!(
        status, 204,
        "case {case:?}: expected TagResource to accept the set the read reported, got {status} \
         with {answer}"
    );
    let restored = bundle_tags(&router, case, &bundle_arn).await;
    assert_eq!(
        restored, held,
        "case {case:?}: expected the retagged bundle to carry the set the read reported, got \
         {restored:?}"
    );
}
