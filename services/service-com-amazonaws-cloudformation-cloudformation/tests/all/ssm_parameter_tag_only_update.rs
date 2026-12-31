// SPDX-License-Identifier: CC0-1.0

//! The VERSION Parameter Store holds for an `AWS::SSM::Parameter` a stack deployed, across a
//! stack UPDATE whose revision of that resource is confined to properties the parameter's own
//! write does not carry.
//!
//! RULE under test: **a resource provider applies a changed declaration through the owning
//! service's own update call only where a property THAT CALL CARRIES changed; a difference
//! confined to properties the call cannot state is applied by the calls that do carry them, so
//! nothing the update call mints is minted.** For `AWS::SSM::Parameter` the call is
//! `PutParameter`, which carries the type's `Name` and the seven members it takes under their
//! own names (`AllowedPattern`, `DataType`, `Description`, `Policies`, `Tier`, `Type`,
//! `Value`) and refuses tags beside `Overwrite` outright — "to add tags to an existing Systems
//! Manager parameter, use the AddTagsToResource operation" (`PutParameter$Tags`), whose output
//! carries no version concept at all. So a revision whose whole difference is `Tags` reaches
//! that service through `AddTagsToResource`/`RemoveTagsFromResource` alone and the parameter
//! keeps the version it had, while a revision of a member the put carries reaches it as a put
//! and the version advances — "if you edit a parameter value, Parameter Store automatically
//! creates a new version" (`PutParameterResult$Version`).
//!
//! Why it matters: a parameter version is a client-visible contract. A consumer pins
//! `/path/param:1`, resolves `{{ssm:/path/param:1}}` in a document or a template, and gates on
//! version equality to detect a real configuration change — so a stack update that mints a
//! version over a cosmetic tag edit makes every pinned reference look stale and walks the
//! parameter toward its version limit.
//!
//! The rows differ along what the rule generalises over — WHICH properties the revision
//! changes: a declared tag re-valued, one added, one removed, the `Tags` property dropped
//! altogether, a declaration restated verbatim, the `Value` revised with the tags left alone,
//! the `Value` and the tags revised together, and the `Description` revised (a member the put
//! carries that is not the value) with the tags left alone. Every row's parameter lives in ONE
//! stack carrying a stack-level tag, so each read also says the tag half of the revision
//! landed whatever the version did.
//!
//! Every outcome is read through the OWNING service's own wire (`ssm GetParameter`,
//! `ssm ListTagsForResource`), never out of CloudFormation's record of what it thinks it did.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::harness::{
    call, create_stack, member, router, settled_stack, stack_event_reasons, xml_text, REGION,
};
use crate::stack_tag_propagation::{tag_members, LOGICAL_ID_TAG, STACK_ID_TAG, STACK_NAME_TAG};
use crate::update_rollback_recovery::ssm;

/// The stack every row is deployed in.
const STACK: &str = "cfn-ssm-parameter-tag-only-update";

/// The stack-level tag the deployment propagates to every resource of the stack. Both
/// revisions state it, so every row expects the parameter to go on carrying it.
const STACK_TAG: (&str, &str) = ("sim2real", "true");

/// The value every row's create declares, and the one the rows that revise the member the put
/// carries state instead.
const CREATED_VALUE: &str = "one";
const REVISED_VALUE: &str = "two";

/// The description every row's create declares, and the one the row that revises that member
/// states instead.
const CREATED_DESCRIPTION: &str = "the setting as created";
const REVISED_DESCRIPTION: &str = "the setting as revised";

/// One row: the logical id and parameter name it declares, the tags and the value and
/// description each revision states, and the version Parameter Store must report once the
/// update has gone through.
struct Row {
    case: &'static str,
    logical_id: &'static str,
    name: &'static str,
    created_tags: Option<&'static [(&'static str, &'static str)]>,
    revised_tags: Option<&'static [(&'static str, &'static str)]>,
    revised_value: &'static str,
    revised_description: &'static str,
    /// The version after the update: 1 where the revision carries no member of the put, and 2
    /// where it carries one — the version that put appended to the one the create wrote.
    expected_version: u64,
}

const ROWS: &[Row] = &[
    Row {
        case: "a declared tag re-valued, every other property restated",
        logical_id: "Revalued",
        name: "/cfn-tag-only/revalued",
        created_tags: Some(&[("Owner", "v1")]),
        revised_tags: Some(&[("Owner", "v2")]),
        revised_value: CREATED_VALUE,
        revised_description: CREATED_DESCRIPTION,
        expected_version: 1,
    },
    Row {
        case: "a tag added beside the one the parameter was created with",
        logical_id: "Added",
        name: "/cfn-tag-only/added",
        created_tags: Some(&[("Owner", "v2")]),
        revised_tags: Some(&[("Owner", "v2"), ("Team", "t1")]),
        revised_value: CREATED_VALUE,
        revised_description: CREATED_DESCRIPTION,
        expected_version: 1,
    },
    Row {
        case: "one of two declared tags removed, the other kept",
        logical_id: "Removed",
        name: "/cfn-tag-only/removed",
        created_tags: Some(&[("Owner", "v2"), ("Team", "t1")]),
        revised_tags: Some(&[("Team", "t1")]),
        revised_value: CREATED_VALUE,
        revised_description: CREATED_DESCRIPTION,
        expected_version: 1,
    },
    Row {
        case: "the Tags property dropped altogether",
        logical_id: "Untagged",
        name: "/cfn-tag-only/untagged",
        created_tags: Some(&[("Owner", "v1")]),
        revised_tags: None,
        revised_value: CREATED_VALUE,
        revised_description: CREATED_DESCRIPTION,
        expected_version: 1,
    },
    Row {
        case: "the whole declaration restated verbatim",
        logical_id: "Restated",
        name: "/cfn-tag-only/restated",
        created_tags: Some(&[("Owner", "v1")]),
        revised_tags: Some(&[("Owner", "v1")]),
        revised_value: CREATED_VALUE,
        revised_description: CREATED_DESCRIPTION,
        expected_version: 1,
    },
    Row {
        case: "the Value revised, the declared tags left alone",
        logical_id: "Revised",
        name: "/cfn-tag-only/revised",
        created_tags: Some(&[("Owner", "v1")]),
        revised_tags: Some(&[("Owner", "v1")]),
        revised_value: REVISED_VALUE,
        revised_description: CREATED_DESCRIPTION,
        expected_version: 2,
    },
    Row {
        case: "the Value and the declared tags revised together",
        logical_id: "Both",
        name: "/cfn-tag-only/both",
        created_tags: Some(&[("Owner", "v1")]),
        revised_tags: Some(&[("Team", "t2")]),
        revised_value: REVISED_VALUE,
        revised_description: CREATED_DESCRIPTION,
        expected_version: 2,
    },
    Row {
        case: "the Description revised, a member the put carries that is not the value",
        logical_id: "Described",
        name: "/cfn-tag-only/described",
        created_tags: Some(&[("Owner", "v1")]),
        revised_tags: Some(&[("Owner", "v1")]),
        revised_value: CREATED_VALUE,
        revised_description: REVISED_DESCRIPTION,
        expected_version: 2,
    },
];

/// The whole stack at one revision: every row's parameter with the properties that revision
/// declares for it.
fn template(revised: bool) -> String {
    let mut resources = json!({});
    for row in ROWS {
        let tags = if revised {
            row.revised_tags
        } else {
            row.created_tags
        };
        let mut properties = json!({
            "Name": row.name,
            "Type": "String",
            "Value": if revised { row.revised_value } else { CREATED_VALUE },
            "Description": if revised { row.revised_description } else { CREATED_DESCRIPTION },
        });
        if let Some(tags) = tags {
            properties["Tags"] = Value::Array(
                tags.iter()
                    .map(|(key, value)| json!({"Key": key, "Value": value}))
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

/// The value and the version Parameter Store holds for one parameter, read through that
/// service's own `GetParameter`.
async fn held_parameter(case: &str, router: &MultiServiceRouter, name: &str) -> (String, u64) {
    let (status_code, body) = ssm(router, "GetParameter", &json!({"Name": name})).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: ssm GetParameter({name}) must answer 200, got {status_code} {body}"
    );
    let value = body
        .pointer("/Parameter/Value")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let version = body
        .pointer("/Parameter/Version")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    (value, version)
}

/// The tags Systems Manager holds for one parameter, read through that service's own
/// `ListTagsForResource` — less the three keys CloudFormation records itself, each of which
/// every read is asserted to go on carrying.
async fn held_tags(
    case: &str,
    router: &MultiServiceRouter,
    name: &str,
) -> BTreeMap<String, String> {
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
    for key in [STACK_NAME_TAG, STACK_ID_TAG, LOGICAL_ID_TAG] {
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
fn wanted_tags(declared: Option<&[(&str, &str)]>) -> BTreeMap<String, String> {
    let mut wanted: BTreeMap<String, String> = declared
        .unwrap_or(&[])
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    wanted.insert(STACK_TAG.0.to_string(), STACK_TAG.1.to_string());
    wanted
}

#[tokio::test]
async fn an_update_puts_the_parameter_only_where_a_member_of_the_put_changed() {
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

    // The create wrote each parameter once, which is the version every row's revision is
    // judged against.
    for row in ROWS {
        let (value, version) = held_parameter(row.case, &router, row.name).await;
        assert_eq!(
            (value.as_str(), version),
            (CREATED_VALUE, 1),
            "case {:?}: expected the create to write {} at version 1, got {value:?} at \
             {version}",
            row.case,
            row.name
        );
        assert_eq!(
            held_tags(row.case, &router, row.name).await,
            wanted_tags(row.created_tags),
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
        let (value, version) = held_parameter(row.case, &router, row.name).await;
        assert_eq!(
            version, row.expected_version,
            "case {:?}: expected ssm GetParameter({}) to report version {}, got {version}",
            row.case, row.name, row.expected_version
        );
        assert_eq!(
            value, row.revised_value,
            "case {:?}: expected {} to hold the value the revision declares, got {value:?}",
            row.case, row.name
        );
        // ...and the tag half of the revision landed whatever the version did.
        let held = held_tags(row.case, &router, row.name).await;
        let wanted = wanted_tags(row.revised_tags);
        assert_eq!(
            held, wanted,
            "case {:?}: expected ssm ListTagsForResource({}) to report exactly {wanted:?}, got \
             {held:?}",
            row.case, row.name
        );
    }
}
