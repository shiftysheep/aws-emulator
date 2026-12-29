// SPDX-License-Identifier: CC0-1.0

//! A task outbound request is taken only when the task it asks for could be created,
//! end to end over the wire.
//!
//! Every case drives real HTTP through the router the production entrypoint serves, so
//! each assertion exercises the restJson1 wire protocol, the modelled constraints and the
//! handler together.
//!
//! The rule under test: a campaign creates a contact only when everything that contact
//! cannot be created without is named, by the request itself or by the campaign's stored
//! default config for that channel — for the task channel, the contact flow or task
//! template `TaskOutboundConfig`'s own documentation requires at task creation time. A
//! task request for which NEITHER side names one is reported as the per-request
//! `InvalidInput` failure and the campaign's buffer holds nothing for it, while either
//! side naming one is enough, since the request's own members override the campaign's
//! defaults for the task it creates.
//!
//! The requirement is on the task's CREATION, not on the configuration: the campaign's
//! `task.defaultOutboundConfig` may hold neither member, so every case here is driven
//! against a campaign the create accepted and `DescribeCampaign` reads back as sent.
//!
//! That a campaign dials only the channels its `channelSubtypeConfig` holds a block for
//! is the rule `task_channel_subtype.rs` owns; a request for an unconfigured channel
//! never reaches this one.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State;

use super::common::{
    call, create_campaign_with, describe_campaign, drive_lifecycle, router_with_engine, Harness,
};

/// The region every case here signs for: one region holds every record a case reads, and
/// nothing in the rule under test is region-dependent.
const REGION: &str = "us-west-2";

/// The instance every campaign here is created on: onboarding it is paid once for the
/// whole suite.
const INSTANCE: &str = "task-creation-instance";

/// The instant every request in this suite expires at — far enough ahead that no case is
/// about expiry, which `outbound_request_expiration.rs` owns.
const FAR_FUTURE: &str = "2099-01-01T00:00:00Z";

/// The name every task request below carries: `taskName` is the one member
/// `TaskChannelSubtypeParameters` marks `@required`, at `@length` 1..1024 (source:
/// `smithy_query(query="shape", shape="TaskChannelSubtypeParameters")`).
const TASK_NAME: &str = "Call the customer back";

/// A `channelSubtypeConfig` whose `task` block carries `default_outbound_config`, in the
/// form the block's own shape requires: `TaskChannelSubtypeConfig` marks `outboundMode`
/// and `defaultOutboundConfig` `@required`, and `TaskOutboundConfig` marks both of its
/// own members optional, so an empty structure is a value the block admits.
fn task_config(default_outbound_config: Value) -> Value {
    json!({"task": {
        "outboundMode": {"agentless": {}},
        "defaultOutboundConfig": default_outbound_config,
    }})
}

/// The `channelSubtypeParameters` of a task request carrying `members` beside the
/// required task name.
fn task_parameters(members: Vec<(&str, Value)>) -> Value {
    let mut block = json!({"taskName": TASK_NAME});
    for (member, value) in members {
        block[member] = value;
    }
    json!({"task": block})
}

/// The client tokens `campaign`'s dial buffer holds, straight out of the store — how a
/// case asserts a refused request was buffered for nothing and an accepted one was taken.
fn buffered(engine: &engine::InMemoryEngine, campaign: &str) -> BTreeSet<String> {
    engine
        .state::<ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State>()
        .lock()
        .campaign(REGION, campaign)
        .expect("the campaign under test")
        .outbound_requests
        .keys()
        .cloned()
        .collect()
}

/// A campaign configured for `config`, started, so it weighs an outbound request.
async fn running_campaign(router: &Harness, name: &str, config: Value) -> String {
    let id = create_campaign_with(
        router,
        REGION,
        INSTANCE,
        name,
        json!({"channelSubtypeConfig": config}),
    )
    .await;
    drive_lifecycle(router, REGION, &id, &["start"], name).await;
    id
}

/// One case: the campaign's whole `channelSubtypeConfig`, the request's whole
/// `channelSubtypeParameters`, and whether the campaign takes that request.
struct Row {
    case: &'static str,
    config: Value,
    parameters: Value,
    taken: bool,
}

/// Every pairing of what the request names with what the campaign's default task config
/// names, plus the empty-string readings of each and a request on another channel
/// altogether: the campaign takes the request exactly when one of the two sides names a
/// contact flow or a task template.
#[tokio::test]
async fn a_task_request_is_taken_only_when_a_flow_or_template_is_named_for_it() {
    let (router, engine) = router_with_engine();

    // A `telephony` block, here only as the channel whose own outbound config states no
    // such requirement: `TelephonyOutboundConfig` marks `connectContactFlowId`
    // `@required`, so a telephony contact names its flow through the block itself.
    let telephony_block = json!({
        "outboundMode": {"agentless": {}},
        "defaultOutboundConfig": {"connectContactFlowId": "flow-0001"}
    });

    let rows = vec![
        Row {
            case: "the request names a contact flow, the stored default names neither",
            config: task_config(json!({})),
            parameters: task_parameters(vec![("contactFlowId", json!("flow-0007"))]),
            taken: true,
        },
        Row {
            case: "the request names a task template, the stored default names neither",
            config: task_config(json!({})),
            parameters: task_parameters(vec![("taskTemplateId", json!("tt-0007"))]),
            taken: true,
        },
        Row {
            case: "the request names both, the stored default names neither",
            config: task_config(json!({})),
            parameters: task_parameters(vec![
                ("contactFlowId", json!("flow-0007")),
                ("taskTemplateId", json!("tt-0007")),
            ]),
            taken: true,
        },
        Row {
            case: "the stored default names a contact flow, the request names neither",
            config: task_config(json!({"contactFlowId": "flow-0002"})),
            parameters: task_parameters(vec![]),
            taken: true,
        },
        Row {
            case: "the stored default names a task template, the request names neither",
            config: task_config(json!({"taskTemplateId": "tt-0002"})),
            parameters: task_parameters(vec![]),
            taken: true,
        },
        Row {
            case: "the stored default names both, the request names neither",
            config: task_config(json!({
                "contactFlowId": "flow-0002",
                "taskTemplateId": "tt-0002"
            })),
            parameters: task_parameters(vec![]),
            taken: true,
        },
        Row {
            case: "the stored default names a task template, the request an empty contact flow",
            config: task_config(json!({"taskTemplateId": "tt-0002"})),
            parameters: task_parameters(vec![("contactFlowId", json!(""))]),
            taken: true,
        },
        Row {
            case: "the stored default names an empty contact flow, the request a task template",
            config: task_config(json!({"contactFlowId": ""})),
            parameters: task_parameters(vec![("taskTemplateId", json!("tt-0007"))]),
            taken: true,
        },
        Row {
            case: "neither side names one",
            config: task_config(json!({})),
            parameters: task_parameters(vec![]),
            taken: false,
        },
        Row {
            // `quickConnectId` is a member of the task parameters the documented
            // requirement does not name, so it satisfies nothing on its own.
            case: "neither side names one, the request naming a quick connect instead",
            config: task_config(json!({})),
            parameters: task_parameters(vec![
                ("quickConnectId", json!("qc-0001")),
                ("taskDescription", json!("Read the notes before calling")),
            ]),
            taken: false,
        },
        Row {
            // `ContactFlowId` declares a `@length` maximum alone, so the empty string is
            // a value the shape admits — and a member carrying it names nothing.
            case: "the request sends an empty contact flow, the stored default names neither",
            config: task_config(json!({})),
            parameters: task_parameters(vec![("contactFlowId", json!(""))]),
            taken: false,
        },
        Row {
            case: "the stored default sends an empty contact flow, the request names neither",
            config: task_config(json!({"contactFlowId": ""})),
            parameters: task_parameters(vec![]),
            taken: false,
        },
        Row {
            // The requirement is the TASK channel's own: a request on a channel whose
            // outbound config states no such sentence is weighed on its own members.
            case: "a telephony request on a campaign whose task default names neither",
            config: json!({
                "task": task_config(json!({}))["task"].clone(),
                "telephony": telephony_block.clone()
            }),
            parameters: json!({
                "telephony": {"destinationPhoneNumber": "+15555550100", "attributes": {}}
            }),
            taken: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let id = running_campaign(
            &router,
            &format!("task-creation-{index}"),
            row.config.clone(),
        )
        .await;

        // The configuration itself is storable whatever it names: the requirement is on
        // the task's creation, so the create took it and a read reports it as sent.
        let campaign = describe_campaign(&router, REGION, &id, case).await;
        assert_eq!(
            campaign["channelSubtypeConfig"], row.config,
            "case {case:?}: expected the stored config to be the one created, got {campaign}"
        );

        let token = format!("token-{index}");
        let (status, body) = call(
            &router,
            REGION,
            "PUT",
            &format!("/v2/campaigns/{id}/outbound-requests"),
            &json!({"outboundRequests": [{
                "clientToken": token,
                "expirationTime": FAR_FUTURE,
                "channelSubtypeParameters": row.parameters,
            }]}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutOutboundRequestBatch expected 200, got {status} {body}"
        );

        let successful = body["successfulRequests"].as_array().map_or(0, Vec::len);
        let failed = body["failedRequests"].as_array().map_or(0, Vec::len);
        assert_eq!(
            (successful, failed),
            if row.taken { (1, 0) } else { (0, 1) },
            "case {case:?}: expected the request reported as {}, got {body}",
            if row.taken { "successful" } else { "failed" }
        );

        let held = buffered(&engine, &id);
        if row.taken {
            assert_eq!(
                body["successfulRequests"][0]["clientToken"].as_str(),
                Some(token.as_str()),
                "case {case:?}: expected the taken request to report its own token, got {body}"
            );
            assert!(
                body["successfulRequests"][0]["id"]
                    .as_str()
                    .is_some_and(|id| !id.is_empty()),
                "case {case:?}: expected the taken request to carry a minted id, got {body}"
            );
            assert!(
                held.contains(&token),
                "case {case:?}: expected the campaign's buffer to hold {token:?}, got {held:?}"
            );
        } else {
            assert_eq!(
                body["failedRequests"][0]["failureCode"].as_str(),
                Some("InvalidInput"),
                "case {case:?}: expected the InvalidInput failure code, got {body}"
            );
            assert_eq!(
                body["failedRequests"][0]["clientToken"].as_str(),
                Some(token.as_str()),
                "case {case:?}: expected the failure to report its own token, got {body}"
            );
            assert!(
                body["failedRequests"][0]["id"].is_null(),
                "case {case:?}: expected no id for a request nothing was buffered for, got {body}"
            );
            assert!(
                held.is_empty(),
                "case {case:?}: expected the campaign's buffer to hold nothing, got {held:?}"
            );
        }
    }
}

/// The rule this crate restates is the model's: `TaskOutboundConfig` states the
/// requirement in its own documentation and marks both of the members it is about
/// optional, on itself and on the parameters a request carries alike — which is why no
/// modelled trait carries it and the handler weighs it.
///
/// Pinned to `smithy-model/` so a refreshed model that made either member `@required`,
/// or dropped the sentence, fails here instead of leaving the emulator enforcing a rule
/// the model no longer states.
#[test]
fn the_task_creation_rule_this_crate_restates_is_the_models() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2.json"
    );
    let text = std::fs::read_to_string(path).expect("the service's Smithy model is readable");
    let model: Value = serde_json::from_str(&text).expect("the service's Smithy model is JSON");
    let shape =
        |name: &str| model["shapes"][format!("com.amazonaws.connectcampaignsv2#{name}")].clone();

    let config = shape("TaskOutboundConfig");
    let documentation = config["traits"]["smithy.api#documentation"]
        .as_str()
        .unwrap_or_default()
        .to_lowercase();
    for stated in [
        "at least one of contactflowid or tasktemplateid",
        "must be provided at task creation time",
    ] {
        assert!(
            documentation.contains(stated),
            "case \"TaskOutboundConfig documentation\": expected the model to state {stated:?}, \
             got {documentation:?}"
        );
    }

    // Neither member is `@required` on either shape, so the centralized constraint walk
    // has nothing to enforce and the rule reaches no modelled trait.
    for structure in ["TaskOutboundConfig", "TaskChannelSubtypeParameters"] {
        let declared = shape(structure);
        for member in ["contactFlowId", "taskTemplateId"] {
            assert!(
                declared["members"][member].is_object(),
                "case \"{structure}.{member}\": expected the model to declare this member, got \
                 {declared}"
            );
            assert!(
                declared["members"][member]["traits"]["smithy.api#required"].is_null(),
                "case \"{structure}.{member}\": expected the member to be optional, since that \
                 is why the handler weighs the rule, got {declared}"
            );
        }
    }

    // The campaign's side of the pair is the block's `defaultOutboundConfig`, which the
    // block marks `@required` while the structure behind it may hold neither member.
    let block = shape("TaskChannelSubtypeConfig");
    assert_eq!(
        block["members"]["defaultOutboundConfig"]["target"],
        json!("com.amazonaws.connectcampaignsv2#TaskOutboundConfig"),
        "case \"TaskChannelSubtypeConfig.defaultOutboundConfig\": expected the block to carry the \
         structure this rule is about, got {block}"
    );
}
