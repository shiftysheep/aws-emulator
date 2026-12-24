// SPDX-License-Identifier: CC0-1.0

//! The TASK channel subtype, end to end over the wire.
//!
//! Every case drives real HTTP through the router the production entrypoint serves, so
//! each assertion exercises the restJson1 wire protocol, the modelled constraints and
//! the handler together.
//!
//! The rules under test, each one the rule for EVERY channel rather than for this one:
//!
//! * a campaign is configured for the channels its `channelSubtypeConfig` holds a block
//!   for, so a config holding the `task` block alone configures a channel, is stored,
//!   and is read back by `DescribeCampaign`;
//! * a campaign dials the channel a request's `channelSubtypeParameters` names exactly
//!   when its stored config holds that channel's block — whether or not the model's
//!   `ChannelSubtype` catalog names the channel — and reports a request for any other
//!   channel as the per-request `InvalidInput` failure;
//! * what a READER reports and what a removal may NAME is that catalog
//!   (`CHANNEL_SUBTYPE_VALUES`), which names four channels and not the task channel, so
//!   `CampaignSummary$channelSubtypes` never carries it and
//!   `DeleteCampaignChannelSubtypeConfig` cannot ask for it;
//! * a map's KEY is weighed against its own key shape wherever such a map arrives, so
//!   the task block's `attributes`, `references` and `segmentAttributes` keys are each
//!   held to their shape's `@length` and `@pattern` — the nested `valueMap` of a segment
//!   attribute included — and a refused batch takes nothing.
//!
//! That a write of the configuration a campaign already holds changes nothing a reader
//! sees — the task block and the other members the model declares included — is the rule
//! `campaign_configuration_is_one_rule.rs` owns, and its table carries the rows for them.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::ops::types::CHANNEL_SUBTYPE_VALUES;
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::service::validation::{
    in_json_document, unanchored,
};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::{
    ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State, ATTRIBUTE_NAME_PATTERN,
    REFERENCE_NAME_MAX_LEN, REFERENCE_NAME_MIN_LEN, SEGMENT_ATTRIBUTE_NAME_MAX_LEN,
    SEGMENT_ATTRIBUTE_NAME_MIN_LEN,
};

use super::common::{
    call, create_campaign_with, describe_campaign, drive_lifecycle, error_code,
    listed_channel_subtypes, router, router_with_engine, Harness,
};

/// The region every case here signs for: one region holds every record a case reads,
/// and nothing in the rules under test is region-dependent.
const REGION: &str = "us-west-2";

/// The instant every request in this suite expires at — far enough ahead that no case is
/// about expiry, which `outbound_request_expiration.rs` owns.
const FAR_FUTURE: &str = "2099-01-01T00:00:00Z";

/// The name every task request below carries: `TaskName` is the one member
/// `TaskChannelSubtypeParameters` marks `@required`, at `@length` 1..1024.
const TASK_NAME: &str = "Call the customer back";

/// The `task` block of a `channelSubtypeConfig`, in the form its own shape requires:
/// `TaskChannelSubtypeConfig` marks `outboundMode` and `defaultOutboundConfig`
/// `@required`, and `TaskOutboundConfig` marks both of its own members optional.
fn task_block() -> Value {
    json!({
        "outboundMode": {"agentless": {}},
        "defaultOutboundConfig": {"contactFlowId": "flow-0002"}
    })
}

/// The `telephony` block of a `channelSubtypeConfig` — here as the catalog channel a
/// task-only campaign is NOT configured for.
fn telephony_block() -> Value {
    json!({
        "outboundMode": {"agentless": {}},
        "defaultOutboundConfig": {"connectContactFlowId": "flow-0001"}
    })
}

/// A JSON object of `entries`, for a map whose KEY is the value under test and so cannot
/// be written as a literal.
fn object(entries: Vec<(&str, Value)>) -> Value {
    Value::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect::<Map<String, Value>>(),
    )
}

/// The `channelSubtypeParameters` of a task request whose block carries `members` beside
/// the required task name.
fn task_parameters(members: Vec<(&str, Value)>) -> Value {
    let mut block = json!({"taskName": TASK_NAME});
    for (member, value) in members {
        block[member] = value;
    }
    json!({"task": block})
}

/// A one-request batch for `campaign` carrying `parameters` under `token`.
async fn put_batch(
    router: &Harness,
    campaign: &str,
    token: &str,
    parameters: Value,
) -> (u16, Value) {
    call(
        router,
        REGION,
        "PUT",
        &format!("/v2/campaigns/{campaign}/outbound-requests"),
        &json!({"outboundRequests": [{
            "clientToken": token,
            "expirationTime": FAR_FUTURE,
            "channelSubtypeParameters": parameters,
        }]}),
    )
    .await
}

/// Whether the batch carrying `parameters` was TAKEN: the batch itself answers 200 and
/// reports its one request either as successful or as failed.
async fn batch_takes(
    router: &Harness,
    campaign: &str,
    token: &str,
    parameters: Value,
    case: &str,
) -> bool {
    let (status, body) = put_batch(router, campaign, token, parameters).await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutOutboundRequestBatch expected 200, got {status} {body}"
    );
    let successful = body["successfulRequests"].as_array().map_or(0, Vec::len);
    let failed = body["failedRequests"].as_array().map_or(0, Vec::len);
    assert_eq!(
        successful + failed,
        1,
        "case {case:?}: expected the one request reported exactly once, got {body}"
    );
    if failed == 1 {
        assert_eq!(
            body["failedRequests"][0]["failureCode"].as_str(),
            Some("InvalidInput"),
            "case {case:?}: expected the InvalidInput failure code, got {body}"
        );
    }
    successful == 1
}

/// The client tokens `campaign`'s dial buffer holds, straight out of the store — how a
/// case asserts a refused batch took nothing and an accepted one was taken.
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

/// A campaign configured for `config` alone, started, so it weighs an outbound request.
async fn running_campaign(router: &Harness, name: &str, config: Value) -> String {
    let id = create_campaign_with(
        router,
        REGION,
        "task-channel-instance",
        name,
        json!({"channelSubtypeConfig": config}),
    )
    .await;
    drive_lifecycle(router, REGION, &id, &["start"], "start the campaign").await;
    id
}

/// A campaign configured for the task channel ALONE is a configured campaign: the block
/// is stored and read back, the campaign dials the task channel, and it dials no channel
/// it holds no block for — and the same holds the other way round once the config is
/// replaced by one naming a catalog channel alone.
#[tokio::test]
async fn a_campaign_dials_the_channel_its_stored_config_holds_the_block_for() {
    let router = router();
    let id = running_campaign(&router, "task-only-campaign", json!({"task": task_block()})).await;

    // Round trip: the block the create was given is the block a read reports.
    let case = "a campaign configured for the task channel alone";
    let campaign = describe_campaign(&router, REGION, &id, case).await;
    assert_eq!(
        campaign["channelSubtypeConfig"],
        json!({"task": task_block()}),
        "case {case:?}: expected the stored config to be the one created, got {campaign}"
    );

    let taken = batch_takes(
        &router,
        &id,
        "task-on-a-task-campaign",
        task_parameters(vec![]),
        case,
    )
    .await;
    assert!(
        taken,
        "case {case:?}: expected a task request to be taken, got it refused"
    );
    let taken = batch_takes(
        &router,
        &id,
        "telephony-on-a-task-campaign",
        json!({"telephony": {"destinationPhoneNumber": "+15555550100", "attributes": {}}}),
        case,
    )
    .await;
    assert!(
        !taken,
        "case {case:?}: expected a telephony request to be refused, got it taken"
    );

    // The config is ONE structure, so writing another replaces it: the channel the
    // campaign dialled is now one it holds no block for, and the other way round.
    let case = "the config replaced by the telephony block alone";
    let (status, body) = call(
        &router,
        REGION,
        "POST",
        &format!("/v2/campaigns/{id}/channel-subtype-config"),
        &json!({"channelSubtypeConfig": {"telephony": telephony_block()}}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateCampaignChannelSubtypeConfig expected 200, got {status} {body}"
    );
    let campaign = describe_campaign(&router, REGION, &id, case).await;
    assert_eq!(
        campaign["channelSubtypeConfig"],
        json!({"telephony": telephony_block()}),
        "case {case:?}: expected the stored config to be the one written, got {campaign}"
    );
    let taken = batch_takes(
        &router,
        &id,
        "task-after-the-replacement",
        task_parameters(vec![]),
        case,
    )
    .await;
    assert!(
        !taken,
        "case {case:?}: expected a task request to be refused, got it taken"
    );
    let taken = batch_takes(
        &router,
        &id,
        "telephony-after-the-replacement",
        json!({"telephony": {"destinationPhoneNumber": "+15555550101", "attributes": {}}}),
        case,
    )
    .await;
    assert!(
        taken,
        "case {case:?}: expected a telephony request to be taken, got it refused"
    );
}

/// What a reader REPORTS and what a removal may NAME is the `ChannelSubtype` catalog,
/// which does not name the task channel: a campaign configured for the task channel
/// beside a catalog one reports only the catalog one, a removal cannot ask for the task
/// block, and the task block still counts as a configured channel when the last catalog
/// block is removed.
#[tokio::test]
async fn the_channel_subtype_catalog_names_the_channels_a_reader_reports() {
    let router = router();
    let case = "a campaign configured for the task and telephony channels";
    let id = running_campaign(
        &router,
        "task-and-telephony-campaign",
        json!({"task": task_block(), "telephony": telephony_block()}),
    )
    .await;

    assert!(
        !CHANNEL_SUBTYPE_VALUES.contains(&"TASK"),
        "case {case:?}: the catalog this rule rests on must not name the task channel, got \
         {CHANNEL_SUBTYPE_VALUES:?}"
    );
    let listed = listed_channel_subtypes(&router, REGION, &id, case).await;
    assert_eq!(
        listed,
        vec!["TELEPHONY".to_string()],
        "case {case:?}: expected the listing to report the catalog channels alone, got {listed:?}"
    );

    // A removal names a `ChannelSubtype`, so there is no value with which to ask for the
    // task block: an off-catalog value is refused as any other is.
    let case = "a removal naming the task channel";
    let (status, body) = call(
        &router,
        REGION,
        "DELETE",
        &format!("/v2/campaigns/{id}/channel-subtype-config?channelSubtype=TASK"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} {body}"
    );
    assert!(
        error_code(&body).ends_with("ValidationException"),
        "case {case:?}: expected ValidationException, got {}",
        error_code(&body)
    );

    // Removing the last CATALOG block is allowed, because the task block the campaign
    // still holds is a configured channel: the emptiness test counts every block the
    // structure carries.
    let case = "the last catalog block removed from a campaign that also holds the task block";
    let (status, body) = call(
        &router,
        REGION,
        "DELETE",
        &format!("/v2/campaigns/{id}/channel-subtype-config?channelSubtype=TELEPHONY"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteCampaignChannelSubtypeConfig expected 200, got {status} {body}"
    );
    let campaign = describe_campaign(&router, REGION, &id, case).await;
    assert_eq!(
        campaign["channelSubtypeConfig"],
        json!({"task": task_block()}),
        "case {case:?}: expected the task block to survive the removal, got {campaign}"
    );
    let listed = listed_channel_subtypes(&router, REGION, &id, case).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: expected the listing to report no catalog channel, got {listed:?}"
    );
    let taken = batch_takes(
        &router,
        &id,
        "task-after-the-removal",
        task_parameters(vec![]),
        case,
    )
    .await;
    assert!(
        taken,
        "case {case:?}: expected a task request to still be taken, got it refused"
    );
}

/// What a row of the key table expects of the batch it sends.
enum Outcome {
    /// The maps are keyed as their shapes admit, so the request is taken.
    Taken,
    /// A key outside its shape, refused with exactly this message.
    RefusedWith(String),
}

/// The requirement clause a refusal states for a key shorter than its key shape's
/// `@length` minimum.
fn min_length_requirement(min: i64) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement clause a refusal states for a key past its key shape's `@length`
/// maximum.
fn max_length_requirement(max: i64) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The longest caller-supplied text a refusal message echoes, pinned to the boundary
/// validator's own ceiling (`MAX_ECHOED_VALUE` in
/// `aws_smithy_schema_server::constraints`), the same figure the crate pins it to: a key
/// past it is echoed as a prefix with its byte count, so a huge key cannot be amplified
/// into a huge response.
const MAX_ECHOED_VALUE: usize = 256;

/// `key` as a refusal message echoes it.
fn echoed(key: &str) -> String {
    if key.len() <= MAX_ECHOED_VALUE {
        key.to_string()
    } else {
        format!("{}... [{} bytes]", &key[..MAX_ECHOED_VALUE], key.len())
    }
}

/// The whole message a map at `member` is refused with when the key `offender` is not
/// one its key shape admits: the validation envelope every constraint refusal in this
/// emulator is worded with, double-encoded as this operation's refusals are.
///
/// The clause QUOTES the key, because neither `TaskReferences` nor `SegmentAttributes`
/// is a map the model marks `@sensitive` — unless the key was too long to travel whole,
/// in which case the clause names the member and the requirement alone, as this
/// service's refusal of any elided value does (`service::validation`).
fn expected_message(member: &str, offender: &str, requirement: &str) -> String {
    let echoed = echoed(offender);
    let clause = if echoed == offender {
        format!("Value '{echoed}' at '{member}.{echoed}.member'")
    } else {
        format!("Value at '{member}.{echoed}.member'")
    };
    in_json_document(&format!(
        "1 validation error detected: {clause} failed to satisfy constraint: {requirement}"
    ))
}

/// The whole message a map the model marks `@sensitive` is refused with: the clause
/// names the entry the key arrived at and the requirement it broke and states no value.
fn expected_message_withholding_the_key(
    member: &str,
    offender: &str,
    requirement: &str,
) -> String {
    in_json_document(&format!(
        "1 validation error detected: Value at '{member}.{offender}.member' failed to \
         satisfy constraint: {requirement}"
    ))
}

/// The path prefix a clause about the first request of a batch is stated under: the task
/// block of that request, as the boundary walk's own path builder spells a list element
/// and the union member inside it.
const FIRST_TASK_REQUEST: &str = "outboundRequests.1.member.channelSubtypeParameters.task";

/// Every map the task block carries is held to its own key shape, over a table spanning
/// the three maps, both published bounds of each length-bounded key shape, the nesting
/// `SegmentAttributes` allows and the `@sensitive` attribute map beside them — and a
/// refused batch takes nothing.
#[tokio::test]
async fn a_task_requests_map_keys_are_judged_by_their_key_shapes() {
    let (router, engine) = router_with_engine();
    let id = running_campaign(&router, "task-key-campaign", json!({"task": task_block()})).await;

    let longest_reference_key = "r".repeat(REFERENCE_NAME_MAX_LEN as usize);
    let past_reference_key = "r".repeat(REFERENCE_NAME_MAX_LEN as usize + 1);
    let longest_segment_key = "s".repeat(SEGMENT_ATTRIBUTE_NAME_MAX_LEN as usize);
    let past_segment_key = "s".repeat(SEGMENT_ATTRIBUTE_NAME_MAX_LEN as usize + 1);
    // `TaskReference` marks both its members `@required`, and `type` takes a
    // `ReferenceType` value (`REFERENCE_TYPE_VALUES`).
    let reference = json!({"value": "https://example.com/orders/1", "type": "URL"});
    let segment_value = json!({"valueInteger": 1});

    let rows: Vec<(String, Value, Outcome)> = vec![
        (
            "every map keyed inside its key shape".to_string(),
            task_parameters(vec![
                ("attributes", json!({"CustomerId": "c-1"})),
                ("references", object(vec![("Order", reference.clone())])),
                (
                    "segmentAttributes",
                    object(vec![("connect:Subtype", json!({"valueString": "TASK"}))]),
                ),
            ]),
            Outcome::Taken,
        ),
        (
            "a reference key at the published length maximum".to_string(),
            task_parameters(vec![(
                "references",
                object(vec![(longest_reference_key.as_str(), reference.clone())]),
            )]),
            Outcome::Taken,
        ),
        (
            "a reference key one character past that maximum".to_string(),
            task_parameters(vec![(
                "references",
                object(vec![(past_reference_key.as_str(), reference.clone())]),
            )]),
            Outcome::RefusedWith(expected_message(
                &format!("{FIRST_TASK_REQUEST}.references"),
                &past_reference_key,
                &max_length_requirement(REFERENCE_NAME_MAX_LEN),
            )),
        ),
        (
            "a reference key below the published length minimum".to_string(),
            task_parameters(vec![(
                "references",
                object(vec![("", reference.clone())]),
            )]),
            Outcome::RefusedWith(expected_message(
                &format!("{FIRST_TASK_REQUEST}.references"),
                "",
                &min_length_requirement(REFERENCE_NAME_MIN_LEN),
            )),
        ),
        (
            "a segment attribute key at the published length maximum".to_string(),
            task_parameters(vec![(
                "segmentAttributes",
                object(vec![(longest_segment_key.as_str(), segment_value.clone())]),
            )]),
            Outcome::Taken,
        ),
        (
            "a segment attribute key one character past that maximum".to_string(),
            task_parameters(vec![(
                "segmentAttributes",
                object(vec![(past_segment_key.as_str(), segment_value.clone())]),
            )]),
            Outcome::RefusedWith(expected_message(
                &format!("{FIRST_TASK_REQUEST}.segmentAttributes"),
                &past_segment_key,
                &max_length_requirement(SEGMENT_ATTRIBUTE_NAME_MAX_LEN),
            )),
        ),
        (
            "a segment attribute key below the published length minimum".to_string(),
            task_parameters(vec![(
                "segmentAttributes",
                object(vec![("", segment_value.clone())]),
            )]),
            Outcome::RefusedWith(expected_message(
                &format!("{FIRST_TASK_REQUEST}.segmentAttributes"),
                "",
                &min_length_requirement(SEGMENT_ATTRIBUTE_NAME_MIN_LEN),
            )),
        ),
        (
            "a NESTED segment attribute key below that minimum".to_string(),
            task_parameters(vec![(
                "segmentAttributes",
                object(vec![(
                    "connect:ContactExpiry",
                    json!({"valueMap": object(vec![("", segment_value.clone())])}),
                )]),
            )]),
            Outcome::RefusedWith(expected_message(
                &format!(
                    "{FIRST_TASK_REQUEST}.segmentAttributes.connect:ContactExpiry.member.valueMap"
                ),
                "",
                &min_length_requirement(SEGMENT_ATTRIBUTE_NAME_MIN_LEN),
            )),
        ),
        (
            "an attribute key outside the attribute key shape's pattern".to_string(),
            task_parameters(vec![("attributes", json!({"Customer Id": "c-1"}))]),
            Outcome::RefusedWith(expected_message_withholding_the_key(
                &format!("{FIRST_TASK_REQUEST}.attributes"),
                "Customer Id",
                &format!(
                    "Member must satisfy regular expression pattern: {}",
                    unanchored(ATTRIBUTE_NAME_PATTERN)
                ),
            )),
        ),
    ];

    for (index, (case, parameters, outcome)) in rows.iter().enumerate() {
        let token = format!("row-{index}");
        let (status, body) = put_batch(&router, &id, &token, parameters.clone()).await;
        let held = buffered(&engine, &id);
        match outcome {
            Outcome::Taken => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected HTTP 200, got {status} {body}"
                );
                assert_eq!(
                    body["failedRequests"].as_array().map_or(0, Vec::len),
                    0,
                    "case {case:?}: expected the request to be taken, got {body}"
                );
                assert!(
                    held.contains(&token),
                    "case {case:?}: expected the campaign's buffer to hold {token:?}, got {held:?}"
                );
            }
            Outcome::RefusedWith(expected) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} {body}"
                );
                assert!(
                    error_code(&body).ends_with("ValidationException"),
                    "case {case:?}: expected ValidationException, got {}",
                    error_code(&body)
                );
                let message = body["message"].as_str().unwrap_or("<no message>");
                assert_eq!(
                    message, expected,
                    "case {case:?}: the refusal was worded {message:?}"
                );
                assert!(
                    !held.contains(&token),
                    "case {case:?}: expected the refused batch to take nothing, got {held:?}"
                );
            }
        }
    }
}

/// The bounds the emulator judges a task map key by are the model's.
///
/// A map key is the one leaf no generated schema carries the constraints of, so the
/// crate restates them once (`state::REFERENCE_NAME_MIN_LEN` and friends). This pins
/// that restatement to `smithy-model/`, so a refreshed model that moved a bound fails
/// here instead of leaving the emulator judging by a stale one.
#[test]
fn the_task_key_rules_this_crate_restates_are_the_models() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2.json"
    );
    let text = std::fs::read_to_string(path).expect("the service's Smithy model is readable");
    let model: Value = serde_json::from_str(&text).expect("the service's Smithy model is JSON");
    let shape =
        |name: &str| model["shapes"][format!("com.amazonaws.connectcampaignsv2#{name}")].clone();

    // (the map, its key's own shape, the bounds this crate restates)
    let maps = [
        (
            "TaskReferences",
            "ReferenceName",
            REFERENCE_NAME_MIN_LEN,
            REFERENCE_NAME_MAX_LEN,
        ),
        (
            "SegmentAttributes",
            "SegmentAttributeName",
            SEGMENT_ATTRIBUTE_NAME_MIN_LEN,
            SEGMENT_ATTRIBUTE_NAME_MAX_LEN,
        ),
    ];
    for (map, key_shape, min, max) in maps {
        let declared = shape(map);
        assert_eq!(
            declared["key"]["target"],
            json!(format!("com.amazonaws.connectcampaignsv2#{key_shape}")),
            "case \"{map} key target\": expected the map to be keyed by the shape this suite \
             asserts, got {declared}"
        );
        assert!(
            declared["traits"]["smithy.api#sensitive"].is_null(),
            "case \"{map} @sensitive\": expected the map to be unmarked, since that is why a \
             refusal quotes the offending key, got {declared}"
        );
        let traits = shape(key_shape)["traits"].clone();
        assert_eq!(
            traits["smithy.api#length"]["min"],
            json!(min),
            "case \"{key_shape} @length min\": the modelled floor must be the one the handlers \
             enforce, got {traits}"
        );
        assert_eq!(
            traits["smithy.api#length"]["max"],
            json!(max),
            "case \"{key_shape} @length max\": the modelled ceiling must be the one the handlers \
             enforce, got {traits}"
        );
    }

    // The task block's own attribute map is the `Attributes` map every other channel
    // carries, so one key shape judges all five.
    let task = shape("TaskChannelSubtypeParameters");
    assert_eq!(
        task["members"]["attributes"]["target"],
        json!("com.amazonaws.connectcampaignsv2#Attributes"),
        "case \"TaskChannelSubtypeParameters.attributes\": expected the task block's attribute \
         map to target Attributes, got {task}"
    );
    // And the task channel is a member of both structures the rules above are about.
    for (structure, member) in [
        ("ChannelSubtypeConfig", "task"),
        ("ChannelSubtypeParameters", "task"),
    ] {
        let declared = shape(structure);
        assert!(
            declared["members"][member].is_object(),
            "case \"{structure}.{member}\": expected the model to declare the task channel \
             here, got {declared}"
        );
    }
}
