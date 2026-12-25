// SPDX-License-Identifier: CC0-1.0

//! The TAGS of an `AWS::SSM::Parameter` a stack deployed, across the stack UPDATE that
//! declares a different set of them.
//!
//! RULE under test: **a resource's tag set is reconciled to the set the deployment in flight
//! states — the resource's own declared `Tags` beside the stack-level tags CloudFormation
//! propagates — so a key the previous template gave the resource and the new one no longer
//! states is REMOVED from the live resource, a key whose value changed is re-valued, and a new
//! key is added; the stack reaches `UPDATE_COMPLETE` and the owning service's own read of the
//! tag set reports exactly that set.** Here the owning service is AWS Systems Manager: its one
//! call that "create[s] or update[s] a parameter in Parameter Store" refuses tags beside
//! `Overwrite` outright, and "to add tags to an existing Systems Manager parameter, use the
//! AddTagsToResource operation" (`PutParameter$Tags`) — so a revised `Tags` property reaches
//! that service as `AddTagsToResource` and `RemoveTagsFromResource`, and
//! `ListTagsForResource` on the parameter name the stack published answers with the tags the
//! revision declares.
//!
//! Why it matters: a stack-managed tag is the source of truth a client keys cost allocation,
//! tag-based IAM conditions and tag-scoped automation off, so a deployment that reports
//! `UPDATE_COMPLETE` while the parameter still carries a key the template dropped keeps
//! matching a resource the template no longer tags.
//!
//! The rows differ along what the rule generalises over — how the declared SET changes and the
//! FORM the revision states it in: one of two tags dropped with the other kept, every declared
//! tag dropped by an empty list and by dropping the property altogether, a value changed, a tag
//! added, a tag renamed (which is one removed and one added), a value emptied, tags introduced
//! on a parameter created with none, and the same set restated beside the `Value` the put
//! carries, which owes the tagging calls nothing at all. Every row's parameter lives in ONE
//! stack carrying a stack-level tag of its own, so each read also says that the propagated tag
//! and the three records CloudFormation keeps itself survive a revision that drops a declared
//! key.
//!
//! Every outcome is read through the OWNING service's own wire (`ssm ListTagsForResource`,
//! `ssm GetParameter`), never out of CloudFormation's record of what it thinks it did.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::harness::{
    call, create_stack, member, router, settled_stack, stack_event_reasons, xml_text, REGION,
};
use crate::stack_tag_propagation::{
    tag_members, LOGICAL_ID_TAG, STACK_ID_TAG, STACK_NAME_TAG,
};
use crate::update_rollback_recovery::ssm;

/// The stack every row is deployed in.
const STACK: &str = "cfn-ssm-parameter-tags";

/// The stack-level tag the deployment propagates to every resource of the stack: it is stated
/// by both revisions, so every row expects the parameter to go on carrying it however the
/// row's own declared tags change.
const STACK_TAG: (&str, &str) = ("sim2real", "true");

/// The three keys CloudFormation records on every resource it provisions, which no declaration
/// states and which no revision is a deployment's to drop.
///
/// Source: `crate::stack_tag_propagation`'s `STACK_NAME_TAG`, `STACK_ID_TAG` and
/// `LOGICAL_ID_TAG`.
fn provenance_keys() -> [&'static str; 3] {
    [STACK_NAME_TAG, STACK_ID_TAG, LOGICAL_ID_TAG]
}

/// One declared tag of the parameter's `Tags` property.
#[derive(Debug, Clone, Copy)]
struct Tag {
    key: &'static str,
    value: &'static str,
}

/// The tag the issue's own case drops, and the sibling it keeps.
const TEAM: Tag = Tag {
    key: "team",
    value: "blue",
};
const TIER: Tag = Tag {
    key: "tier",
    value: "gold",
};

/// The same key as [`TEAM`] with another value, which is the same tag re-valued.
const TEAM_REVALUED: Tag = Tag {
    key: "team",
    value: "green",
};

/// The same key again with the value a tag may be at its smallest: a value, not the absence of
/// a tag.
const TEAM_EMPTIED: Tag = Tag {
    key: "team",
    value: "",
};

/// The first tag under a DIFFERENT key: a rename is one tag removed and one tag added.
const TEAM_RENAMED: Tag = Tag {
    key: "squad",
    value: "blue",
};

/// The parameter `Value` every row's create declares, and the one the row that also revises
/// the member the put carries states instead.
const CREATED_VALUE: &str = "created";
const REVISED_VALUE: &str = "revised";

/// One row: the logical id and parameter name it declares, the tag list the create and the
/// revision state, and the parameter value the revision declares. `None` is the property not
/// stated at all, which is a different declaration from the empty list.
struct Row {
    case: &'static str,
    logical_id: &'static str,
    name: &'static str,
    created: Option<&'static [Tag]>,
    revised: Option<&'static [Tag]>,
    revised_value: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "one of two declared tags dropped, the other kept",
        logical_id: "DroppedOne",
        name: "/cfn-ssm-parameter-tags/dropped-one",
        created: Some(&[TEAM, TIER]),
        revised: Some(&[TIER]),
        revised_value: CREATED_VALUE,
    },
    Row {
        case: "the one declared tag dropped, the property stated as an empty list",
        logical_id: "Cleared",
        name: "/cfn-ssm-parameter-tags/cleared",
        created: Some(&[TEAM]),
        revised: Some(&[]),
        revised_value: CREATED_VALUE,
    },
    Row {
        case: "the one declared tag dropped, the property no longer stated at all",
        logical_id: "Dropped",
        name: "/cfn-ssm-parameter-tags/dropped",
        created: Some(&[TEAM]),
        revised: None,
        revised_value: CREATED_VALUE,
    },
    Row {
        case: "a declared tag's value changed, every other property restated",
        logical_id: "Revalued",
        name: "/cfn-ssm-parameter-tags/revalued",
        created: Some(&[TEAM]),
        revised: Some(&[TEAM_REVALUED]),
        revised_value: CREATED_VALUE,
    },
    Row {
        case: "a tag added beside the one the parameter was created with",
        logical_id: "Added",
        name: "/cfn-ssm-parameter-tags/added",
        created: Some(&[TEAM]),
        revised: Some(&[TEAM, TIER]),
        revised_value: CREATED_VALUE,
    },
    Row {
        case: "the one tag renamed, which is one tag removed and another added",
        logical_id: "Renamed",
        name: "/cfn-ssm-parameter-tags/renamed",
        created: Some(&[TEAM]),
        revised: Some(&[TEAM_RENAMED]),
        revised_value: CREATED_VALUE,
    },
    Row {
        case: "the one tag's value emptied, which is a value and not the absence of a tag",
        logical_id: "Emptied",
        name: "/cfn-ssm-parameter-tags/emptied",
        created: Some(&[TEAM]),
        revised: Some(&[TEAM_EMPTIED]),
        revised_value: CREATED_VALUE,
    },
    Row {
        case: "tags declared on a parameter that was created with none",
        logical_id: "Introduced",
        name: "/cfn-ssm-parameter-tags/introduced",
        created: None,
        revised: Some(&[TEAM, TIER]),
        revised_value: CREATED_VALUE,
    },
    Row {
        case: "a tag dropped beside the Value the put carries, both halves of one revision",
        logical_id: "Revised",
        name: "/cfn-ssm-parameter-tags/revised",
        created: Some(&[TEAM, TIER]),
        revised: Some(&[TIER]),
        revised_value: REVISED_VALUE,
    },
    Row {
        case: "the same tags restated, only the Value the put carries revised",
        logical_id: "Restated",
        name: "/cfn-ssm-parameter-tags/restated",
        created: Some(&[TEAM, TIER]),
        revised: Some(&[TEAM, TIER]),
        revised_value: REVISED_VALUE,
    },
];

/// The whole stack at one revision: every row's parameter with the tag list and the value this
/// revision declares for it.
fn template(revised: bool) -> String {
    let mut resources = json!({});
    for row in ROWS {
        let tags = if revised { row.revised } else { row.created };
        let value = if revised {
            row.revised_value
        } else {
            CREATED_VALUE
        };
        let mut properties = json!({
            "Name": row.name,
            "Type": "String",
            "Value": value,
        });
        if let Some(tags) = tags {
            properties["Tags"] = Value::Array(
                tags.iter()
                    .map(|tag| json!({"Key": tag.key, "Value": tag.value}))
                    .collect(),
            );
        }
        resources[row.logical_id] = json!({
            "Type": "AWS::SSM::Parameter",
            "Properties": properties,
        });
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": resources,
    })
    .to_string()
}

/// The tags Systems Manager holds for one parameter, read through that service's own
/// `ListTagsForResource` by the name the stack published — LESS the three keys CloudFormation
/// records itself, each of which every read is asserted to go on carrying.
async fn held_tags(case: &str, router: &MultiServiceRouter, name: &str) -> BTreeMap<String, String> {
    let (status_code, body) = ssm(
        router,
        "ListTagsForResource",
        &json!({"ResourceType": "Parameter", "ResourceId": name}),
    )
    .await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: ssm ListTagsForResource({name}) must answer 200, got {status_code} \
         {body}"
    );
    let mut held: BTreeMap<String, String> = body["TagList"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|tag| {
                    Some((
                        tag["Key"].as_str()?.to_string(),
                        tag["Value"].as_str().unwrap_or_default().to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    for key in provenance_keys() {
        assert!(
            held.contains_key(key),
            "case {case:?}: expected the parameter to go on carrying CloudFormation's own \
             {key:?} record, got {held:?}"
        );
        held.remove(key);
    }
    held
}

/// The tags a declaration asks the parameter to end up carrying: its own declared set beside
/// the stack-level tag the deployment propagates to every resource of the stack.
fn wanted_tags(declared: Option<&[Tag]>) -> BTreeMap<String, String> {
    let mut wanted: BTreeMap<String, String> = declared
        .unwrap_or(&[])
        .iter()
        .map(|tag| (tag.key.to_string(), tag.value.to_string()))
        .collect();
    wanted.insert(STACK_TAG.0.to_string(), STACK_TAG.1.to_string());
    wanted
}

/// The value Parameter Store holds for one parameter, read through that service's own wire.
async fn held_value(case: &str, router: &MultiServiceRouter, name: &str) -> String {
    let (status_code, body) = ssm(router, "GetParameter", &json!({"Name": name})).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: ssm GetParameter({name}) must answer 200, got {status_code} {body}"
    );
    body.pointer("/Parameter/Value")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

#[tokio::test]
async fn an_update_reconciles_the_declared_tags_of_the_parameter_it_deployed() {
    let router = router();

    let (status_code, body) = create_stack(
        &router,
        STACK,
        &template(false),
        &tag_members(&[STACK_TAG]),
    )
    .await;
    assert_eq!(
        status_code, 200,
        "CreateStack must answer 200, got {status_code} {body}"
    );
    let described = settled_stack("the create", &router, REGION, STACK).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "expected the stack to deploy, got {described} (reasons {:?})",
        stack_event_reasons(&router, REGION, STACK).await
    );

    // The tags the CREATE asked for are each parameter's, which is what makes the update's
    // reconciliation observable at all.
    for row in ROWS {
        assert_eq!(
            held_tags(row.case, &router, row.name).await,
            wanted_tags(row.created),
            "case {:?}: expected the create to leave the declared tags on {}",
            row.case,
            row.name
        );
    }

    let (status_code, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", STACK),
            member("TemplateBody", &template(true)),
        ],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "UpdateStack must answer 200, got {status_code} {body}"
    );
    let described = settled_stack("the update", &router, REGION, STACK).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::UPDATE_COMPLETE),
        "expected the update to complete, got {described} (reasons {:?})",
        stack_event_reasons(&router, REGION, STACK).await
    );

    for row in ROWS {
        let held = held_tags(row.case, &router, row.name).await;
        let wanted = wanted_tags(row.revised);
        assert_eq!(
            held, wanted,
            "case {:?}: expected ssm ListTagsForResource({}) to report exactly {wanted:?}, got \
             {held:?}",
            row.case, row.name
        );
        // ...and the member the parameter's own put carries landed on it, so the configuration
        // half of the revision is applied beside the tagging half.
        let value = held_value(row.case, &router, row.name).await;
        assert_eq!(
            value, row.revised_value,
            "case {:?}: expected {} to hold the revised value, got {value:?}",
            row.case, row.name
        );
    }
}
