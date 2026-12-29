// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what one `@idempotencyToken` of this service STANDS FOR.
//!
//! The RULE pinned here: a token stands for ONE request. Replaying it answers with the
//! resource that request produced, and presenting it with a request that differs in ANY
//! member deciding the resource — with the modelled defaults resolved — is the modelled
//! `ConflictException` (HTTP 409) rather than a second resource or a success reporting the
//! first one. It holds for every operation of this service that models such a token:
//! `CreateChannel`, `CreateChannelFlow` and `SendChannelMessage`.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the
//! wire in, restJson1 response out — and every answer is read back out of the one persisted
//! store, so a refusal that wrote something, or an answer that reported a resource nothing
//! created, cannot pass.
//!
//! The tables span what the rule generalises over rather than one recorded request: a member
//! that APPEARS, one that CHANGES value and one that DISAPPEARS; scalars, structures, lists
//! and a map; and, on the other side of the rule, requests that differ only in a member the
//! service resolves to the same value, which replay instead of conflicting.

use serde_json::{json, Value};

use crate::channel_membership::{
    Emulator, Reply, APP_INSTANCE, BANNED, BOT, CREATOR, INSUFFICIENT_ACCESS, MEMBER, OUTSIDER,
};
use crate::channel_messaging::encode;
use crate::sub_channels::{
    add_member as add_elastic_member, channel as elastic_channel, configuration,
    member as numbered_member,
};

/// The `Message` a request whose `ClientRequestToken` already stands for a DIFFERENT
/// request is refused with, as AWS words that refusal: fixed text, with nothing of the
/// request in it.
pub(crate) const TOKEN_CONFLICT: &str =
    "The provided ClientRequestToken is already associated with an existing resource.";

/// The sentence a send whose `Target` the channel cannot address is refused with, and the one
/// a message operation on an ELASTIC channel that addresses no sub-channel of it is refused
/// with. Stated here rather than read from the implementation for the reason the sibling
/// suites state it: the sentence is what the service owes its callers, so a suite that read it
/// from the implementation could not tell a changed sentence from an unchanged one.
const TARGET_NOT_A_MEMBER: &str = "Target must be a member of the channel.";
/// The elastic half of that pair, stated for the same reason.
const ELASTIC_SUB_CHANNEL_REQUIRED: &str = "Elastic channel must specify SubChannelId.";

/// A processor Lambda ARN inside the modelled `LambdaFunctionArn` pattern, for the channel
/// flows the flow table creates.
const PROCESSOR_LAMBDA: &str = "arn:aws:lambda:us-east-1:111122223333:function:redact-profanity";
/// A second one, so a row can change a processor's function.
const OTHER_PROCESSOR_LAMBDA: &str = "arn:aws:lambda:us-east-1:111122223333:function:translate";

/// One row of a token table: the member the second request differs in, and the value that
/// member takes in the FIRST request and in the second one. `None` means the request leaves
/// the member out altogether, so a row covers a member appearing and disappearing as well as
/// changing.
#[derive(Debug)]
struct TokenCase {
    label: &'static str,
    member: &'static str,
    first: Option<Value>,
    second: Option<Value>,
}

/// `request` with `member` set to `value`, or with `member` removed when it is `None`.
///
/// `pub(crate)` for the reason every harness in this ONE test binary is shared rather than
/// copied: the sibling suites that drive the same token rule build their second request
/// through it.
pub(crate) fn with_member(request: &Value, member: &str, value: Option<&Value>) -> Value {
    let mut request = request.clone();
    match value {
        Some(value) => request[member] = value.clone(),
        None => {
            if let Some(object) = request.as_object_mut() {
                object.remove(member);
            }
        }
    }
    request
}

/// Assert `reply` is the modelled token conflict: HTTP 409, `ConflictException` and the one
/// sentence this service words that refusal with. `pub(crate)` for the reason
/// [`with_member`] is.
pub(crate) fn assert_token_conflict(case: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 409,
        "case {case:?}: a token standing for another request must answer 409, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_code(),
        "ConflictException",
        "case {case:?}: wrong error code, body {:?}",
        reply.body
    );
    assert_eq!(
        reply.error_message(),
        TOKEN_CONFLICT,
        "case {case:?}: wrong conflict message, body {:?}",
        reply.body
    );
}

/// An `ElasticChannelConfiguration` inside the model's own bounds
/// (`smithy_query(query="shape", shape="ElasticChannelConfiguration")`: `MaximumSubChannels`
/// min 2, `TargetMembershipsPerSubChannel` min 2, `MinimumMembershipPercentage` range
/// 1..40).
fn elastic(maximum_sub_channels: i64, target: i64) -> Value {
    json!({
        "MaximumSubChannels": maximum_sub_channels,
        "TargetMembershipsPerSubChannel": target,
        "MinimumMembershipPercentage": 40,
    })
}

/// `ExpirationSettings` inside the model's own bounds
/// (`smithy_query(query="shape", shape="ExpirationSettings")`: `ExpirationDays` range
/// 1..5475, `ExpirationCriterion` one of `CREATED_TIMESTAMP` | `LAST_MESSAGE_TIMESTAMP`).
fn expiration(days: i64, criterion: &str) -> Value {
    json!({ "ExpirationDays": days, "ExpirationCriterion": criterion })
}

/// One channel-flow processor, as the model declares one
/// (`smithy_query(query="shape", shape="Processor")`: `ExecutionOrder` range 1..3,
/// `FallbackAction` one of `ABORT` | `CONTINUE`).
fn processor(name: &str, order: i64, fallback: &str, lambda: &str) -> Value {
    json!({
        "Name": name,
        "Configuration": { "Lambda": { "ResourceArn": lambda, "InvocationType": "ASYNC" } },
        "ExecutionOrder": order,
        "FallbackAction": fallback,
    })
}

/// A `TagList` from its pairs, as the wire shape carries them.
fn tags(pairs: &[(&str, &str)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

/// Everything a later caller can see of the channel `arn` names: what `DescribeChannel`
/// reports, the members `ListChannelMemberships` reports and the tags
/// `ListTagsForResource` reports. The three reads together are what a conflicting create
/// must leave untouched.
async fn channel_view(emulator: &Emulator, arn: &str) -> Value {
    let described = emulator
        .call(CREATOR, "GET", &format!("/channels/{}", encode(arn)), None)
        .await;
    let members = emulator
        .call(
            CREATOR,
            "GET",
            &format!("/channels/{}/memberships", encode(arn)),
            None,
        )
        .await;
    let tags = emulator
        .call(CREATOR, "GET", &format!("/tags?arn={}", encode(arn)), None)
        .await;
    json!({
        "Channel": described.body,
        "Memberships": members.body,
        "Tags": tags.body,
    })
}

/// How many channels [`APP_INSTANCE`] holds, so a case can prove no second resource was
/// minted.
async fn channel_count(emulator: &Emulator) -> usize {
    let listed = emulator
        .call(
            CREATOR,
            "GET",
            &format!("/channels?app-instance-arn={}", encode(APP_INSTANCE)),
            None,
        )
        .await;
    listed.body["Channels"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// How many channel flows [`APP_INSTANCE`] holds.
async fn channel_flow_count(emulator: &Emulator) -> usize {
    let listed = emulator
        .call(
            CREATOR,
            "GET",
            &format!("/channel-flows?app-instance-arn={}", encode(APP_INSTANCE)),
            None,
        )
        .await;
    listed.body["ChannelFlows"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// RULE: a `CreateChannel` whose `ClientRequestToken` already stands for a create asking
/// for a DIFFERENT channel is refused with the modelled 409, writes nothing and changes
/// nothing — and that comparison covers every member of the request that decides the
/// channel, not only its name, mode, privacy and metadata.
///
/// The rows span a member appearing, changing and disappearing, over each kind of member
/// `CreateChannel` carries: scalars (`Name`, `Mode`, `Privacy`, `Metadata`, `ChannelId`),
/// structures (`ElasticChannelConfiguration`, `ExpirationSettings`) and lists (`MemberArns`,
/// `ModeratorArns`, `Tags`).
#[tokio::test]
async fn a_create_channel_token_carrying_a_different_request_conflicts() {
    let cases = [
        TokenCase {
            label: "an elastic configuration appears",
            member: "ElasticChannelConfiguration",
            first: None,
            second: Some(elastic(2, 2)),
        },
        TokenCase {
            label: "an elastic configuration changes its MaximumSubChannels",
            member: "ElasticChannelConfiguration",
            first: Some(elastic(2, 2)),
            second: Some(elastic(3, 2)),
        },
        TokenCase {
            label: "an elastic configuration changes its TargetMembershipsPerSubChannel",
            member: "ElasticChannelConfiguration",
            first: Some(elastic(2, 2)),
            second: Some(elastic(2, 3)),
        },
        TokenCase {
            label: "an elastic configuration disappears",
            member: "ElasticChannelConfiguration",
            first: Some(elastic(2, 2)),
            second: None,
        },
        TokenCase {
            label: "expiration settings appear",
            member: "ExpirationSettings",
            first: None,
            second: Some(expiration(1, "CREATED_TIMESTAMP")),
        },
        TokenCase {
            label: "expiration settings change their interval",
            member: "ExpirationSettings",
            first: Some(expiration(1, "CREATED_TIMESTAMP")),
            second: Some(expiration(5475, "CREATED_TIMESTAMP")),
        },
        TokenCase {
            label: "expiration settings change their criterion",
            member: "ExpirationSettings",
            first: Some(expiration(30, "CREATED_TIMESTAMP")),
            second: Some(expiration(30, "LAST_MESSAGE_TIMESTAMP")),
        },
        TokenCase {
            label: "expiration settings disappear",
            member: "ExpirationSettings",
            first: Some(expiration(30, "LAST_MESSAGE_TIMESTAMP")),
            second: None,
        },
        TokenCase {
            label: "seeded members appear",
            member: "MemberArns",
            first: None,
            second: Some(json!([MEMBER])),
        },
        TokenCase {
            label: "a seeded member is added",
            member: "MemberArns",
            first: Some(json!([MEMBER])),
            second: Some(json!([MEMBER, OUTSIDER])),
        },
        TokenCase {
            label: "a seeded member is replaced",
            member: "MemberArns",
            first: Some(json!([MEMBER])),
            second: Some(json!([BOT])),
        },
        TokenCase {
            label: "seeded moderators appear",
            member: "ModeratorArns",
            first: None,
            second: Some(json!([MEMBER])),
        },
        TokenCase {
            label: "a seeded moderator is replaced",
            member: "ModeratorArns",
            first: Some(json!([MEMBER])),
            second: Some(json!([OUTSIDER])),
        },
        TokenCase {
            label: "tags appear",
            member: "Tags",
            first: None,
            second: Some(tags(&[("env", "dev")])),
        },
        TokenCase {
            label: "a tag is re-valued",
            member: "Tags",
            first: Some(tags(&[("env", "dev")])),
            second: Some(tags(&[("env", "prod")])),
        },
        TokenCase {
            label: "a tag is added",
            member: "Tags",
            first: Some(tags(&[("env", "dev")])),
            second: Some(tags(&[("env", "dev"), ("team", "chat")])),
        },
        TokenCase {
            label: "tags disappear",
            member: "Tags",
            first: Some(tags(&[("env", "dev")])),
            second: None,
        },
        TokenCase {
            label: "a chosen ChannelId appears",
            member: "ChannelId",
            first: None,
            second: Some(json!("chosen-id")),
        },
        TokenCase {
            label: "a chosen ChannelId changes",
            member: "ChannelId",
            first: Some(json!("first-id")),
            second: Some(json!("second-id")),
        },
        TokenCase {
            label: "the name changes",
            member: "Name",
            first: Some(json!("team")),
            second: Some(json!("team-two")),
        },
        TokenCase {
            label: "the mode changes",
            member: "Mode",
            first: None,
            second: Some(json!("RESTRICTED")),
        },
        TokenCase {
            label: "the privacy changes",
            member: "Privacy",
            first: Some(json!("PUBLIC")),
            second: Some(json!("PRIVATE")),
        },
        TokenCase {
            label: "metadata appears",
            member: "Metadata",
            first: None,
            second: Some(json!("{\"topic\":\"ops\"}")),
        },
    ];

    let emulator = Emulator::new();
    for (index, case) in cases.iter().enumerate() {
        let base = json!({
            "AppInstanceArn": APP_INSTANCE,
            "Name": "token-rule",
            "ClientRequestToken": format!("create-tok-{index}"),
        });
        let first = with_member(&base, case.member, case.first.as_ref());
        let created = emulator.call(CREATOR, "POST", "/channels", Some(&first)).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: the first CreateChannel must answer 201, got {} {:?}",
            case.label, created.status, created.body
        );
        let arn = created.body["ChannelArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no ChannelArn, body {:?}", case.label, created.body))
            .to_string();
        let before = channel_view(&emulator, &arn).await;
        let channels_before = channel_count(&emulator).await;

        // The same token with the second request: a conflict, not the first channel.
        let second = with_member(&base, case.member, case.second.as_ref());
        let reply = emulator
            .call(CREATOR, "POST", "/channels", Some(&second))
            .await;
        assert_token_conflict(case.label, &reply);

        // And the refusal wrote nothing: the channel the first create produced is exactly
        // as it was, and no second channel was minted.
        let after = channel_view(&emulator, &arn).await;
        assert_eq!(
            after, before,
            "case {:?}: the refused create must leave the stored channel untouched",
            case.label
        );
        assert_eq!(
            channel_count(&emulator).await,
            channels_before,
            "case {:?}: the refused create must mint no second channel",
            case.label
        );

        // A true replay of the FIRST request is still answered with the first channel.
        let replay = emulator.call(CREATOR, "POST", "/channels", Some(&first)).await;
        assert_eq!(
            (replay.status, replay.body["ChannelArn"].as_str()),
            (201, Some(arn.as_str())),
            "case {:?}: a replay of the first request must answer 201 with {arn:?}, got {} {:?}",
            case.label,
            replay.status,
            replay.body
        );
    }
}

/// RULE (the other side of the same one): two `CreateChannel` requests that ask for the
/// SAME channel — differing only in a member the service resolves to the value the first
/// request resolved to — are a replay, answered with the first channel's ARN, and no second
/// channel is minted.
///
/// The rows span the members `CreateChannel` resolves a documented default for (`Mode`
/// defaults to `UNRESTRICTED`, `Privacy` to `PUBLIC`), given explicitly on one side and
/// omitted on the other, in both directions, plus the byte-identical replay.
#[tokio::test]
async fn a_create_channel_token_replays_for_a_request_asking_for_the_same_channel() {
    let cases = [
        TokenCase {
            label: "the identical request",
            member: "Metadata",
            first: Some(json!("same")),
            second: Some(json!("same")),
        },
        TokenCase {
            label: "the default Mode spelled out",
            member: "Mode",
            first: None,
            second: Some(json!("UNRESTRICTED")),
        },
        TokenCase {
            label: "the default Mode left out",
            member: "Mode",
            first: Some(json!("UNRESTRICTED")),
            second: None,
        },
        TokenCase {
            label: "the default Privacy spelled out",
            member: "Privacy",
            first: None,
            second: Some(json!("PUBLIC")),
        },
        TokenCase {
            label: "the default Privacy left out",
            member: "Privacy",
            first: Some(json!("PUBLIC")),
            second: None,
        },
    ];

    let emulator = Emulator::new();
    for (index, case) in cases.iter().enumerate() {
        let base = json!({
            "AppInstanceArn": APP_INSTANCE,
            "Name": "replayed",
            "ClientRequestToken": format!("replay-tok-{index}"),
        });
        let first = with_member(&base, case.member, case.first.as_ref());
        let created = emulator.call(CREATOR, "POST", "/channels", Some(&first)).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: the first CreateChannel must answer 201, got {} {:?}",
            case.label, created.status, created.body
        );
        let arn = created.body["ChannelArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no ChannelArn, body {:?}", case.label, created.body))
            .to_string();
        let channels_before = channel_count(&emulator).await;

        let second = with_member(&base, case.member, case.second.as_ref());
        let replay = emulator
            .call(CREATOR, "POST", "/channels", Some(&second))
            .await;
        assert_eq!(
            (replay.status, replay.body["ChannelArn"].as_str()),
            (201, Some(arn.as_str())),
            "case {:?}: a request asking for the same channel must replay with {arn:?}, got {} {:?}",
            case.label,
            replay.status,
            replay.body
        );
        assert_eq!(
            channel_count(&emulator).await,
            channels_before,
            "case {:?}: a replay must mint no second channel",
            case.label
        );
    }
}

/// RULE: the same rule on `CreateChannelFlow` — a token already standing for a create of
/// another channel flow is the modelled 409, and no second flow is minted; a replay of the
/// first request still answers with the first flow's ARN.
///
/// The rows span the members `CreateChannelFlow` carries: its `Name`, its `Processors` (a
/// processor's function, execution order, fallback action and name, and the number of them
/// up to the modelled `ProcessorList len 1..3`) and its `Tags`, each appearing, changing
/// value and disappearing.
#[tokio::test]
async fn a_create_channel_flow_token_carrying_a_different_request_conflicts() {
    let cases = [
        TokenCase {
            label: "the name changes",
            member: "Name",
            first: Some(json!("flow-a")),
            second: Some(json!("flow-b")),
        },
        TokenCase {
            label: "a processor's Lambda function changes",
            member: "Processors",
            first: Some(json!([processor("only", 1, "ABORT", PROCESSOR_LAMBDA)])),
            second: Some(json!([processor("only", 1, "ABORT", OTHER_PROCESSOR_LAMBDA)])),
        },
        TokenCase {
            label: "a processor's execution order changes",
            member: "Processors",
            first: Some(json!([processor("only", 1, "ABORT", PROCESSOR_LAMBDA)])),
            second: Some(json!([processor("only", 3, "ABORT", PROCESSOR_LAMBDA)])),
        },
        TokenCase {
            label: "a processor's fallback action changes",
            member: "Processors",
            first: Some(json!([processor("only", 1, "ABORT", PROCESSOR_LAMBDA)])),
            second: Some(json!([processor("only", 1, "CONTINUE", PROCESSOR_LAMBDA)])),
        },
        TokenCase {
            label: "a processor's name changes",
            member: "Processors",
            first: Some(json!([processor("only", 1, "ABORT", PROCESSOR_LAMBDA)])),
            second: Some(json!([processor("renamed", 1, "ABORT", PROCESSOR_LAMBDA)])),
        },
        TokenCase {
            label: "a second processor is declared",
            member: "Processors",
            first: Some(json!([processor("first", 1, "ABORT", PROCESSOR_LAMBDA)])),
            second: Some(json!([
                processor("first", 1, "ABORT", PROCESSOR_LAMBDA),
                processor("second", 2, "CONTINUE", OTHER_PROCESSOR_LAMBDA),
            ])),
        },
        TokenCase {
            // The modelled `ProcessorList len 1..3`
            // (`smithy_query(query="shape", shape="ProcessorList")`) at its upper bound: the
            // longest list a create may carry is still compared member by member.
            label: "the processors grow to the modelled maximum",
            member: "Processors",
            first: Some(json!([
                processor("first", 1, "ABORT", PROCESSOR_LAMBDA),
                processor("second", 2, "CONTINUE", OTHER_PROCESSOR_LAMBDA),
            ])),
            second: Some(json!([
                processor("first", 1, "ABORT", PROCESSOR_LAMBDA),
                processor("second", 2, "CONTINUE", OTHER_PROCESSOR_LAMBDA),
                processor("third", 3, "CONTINUE", PROCESSOR_LAMBDA),
            ])),
        },
        TokenCase {
            label: "tags appear",
            member: "Tags",
            first: None,
            second: Some(tags(&[("env", "dev")])),
        },
        TokenCase {
            label: "a tag is re-valued",
            member: "Tags",
            first: Some(tags(&[("env", "dev")])),
            second: Some(tags(&[("env", "prod")])),
        },
        TokenCase {
            label: "a tag is added",
            member: "Tags",
            first: Some(tags(&[("env", "dev")])),
            second: Some(tags(&[("env", "dev"), ("team", "chat")])),
        },
        TokenCase {
            label: "tags disappear",
            member: "Tags",
            first: Some(tags(&[("env", "dev")])),
            second: None,
        },
    ];

    let emulator = Emulator::new();
    for (index, case) in cases.iter().enumerate() {
        let base = json!({
            "AppInstanceArn": APP_INSTANCE,
            "Name": "flow-rule",
            "ClientRequestToken": format!("flow-tok-{index}"),
            "Processors": [processor("only", 1, "ABORT", PROCESSOR_LAMBDA)],
        });
        let first = with_member(&base, case.member, case.first.as_ref());
        let created = emulator
            .call(CREATOR, "POST", "/channel-flows", Some(&first))
            .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: the first CreateChannelFlow must answer 201, got {} {:?}",
            case.label, created.status, created.body
        );
        let arn = created.body["ChannelFlowArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: no ChannelFlowArn, body {:?}",
                    case.label, created.body
                )
            })
            .to_string();
        let described = emulator
            .call(
                CREATOR,
                "GET",
                &format!("/channel-flows/{}", encode(&arn)),
                None,
            )
            .await;
        let flows_before = channel_flow_count(&emulator).await;

        let second = with_member(&base, case.member, case.second.as_ref());
        let reply = emulator
            .call(CREATOR, "POST", "/channel-flows", Some(&second))
            .await;
        assert_token_conflict(case.label, &reply);

        let after = emulator
            .call(
                CREATOR,
                "GET",
                &format!("/channel-flows/{}", encode(&arn)),
                None,
            )
            .await;
        assert_eq!(
            after.body, described.body,
            "case {:?}: the refused create must leave the stored channel flow untouched",
            case.label
        );
        assert_eq!(
            channel_flow_count(&emulator).await,
            flows_before,
            "case {:?}: the refused create must mint no second channel flow",
            case.label
        );

        let replay = emulator
            .call(CREATOR, "POST", "/channel-flows", Some(&first))
            .await;
        assert_eq!(
            (replay.status, replay.body["ChannelFlowArn"].as_str()),
            (201, Some(arn.as_str())),
            "case {:?}: a replay of the first request must answer 201 with {arn:?}, got {} {:?}",
            case.label,
            replay.status,
            replay.body
        );
    }
}

/// RULE: the same rule on `SendChannelMessage` — a token already standing for a send of
/// another message is the modelled 409, no second message is appended, and a replay of the
/// first send still answers with its `MessageId`.
///
/// The rows span the members `SendChannelMessage` carries beside its content: the message
/// `Type` and `Persistence`, its `Metadata` and `ContentType`, its `PushNotification`, its
/// `MessageAttributes` map and its `Target` list — each of them appearing, changing value
/// and disappearing, because any of the three makes the second send a different request.
/// Every row also reads the appended message back through `GetChannelMessage`, so a send
/// answered as a replay while the member it asked to change was discarded cannot pass.
#[tokio::test]
async fn a_send_channel_message_token_carrying_a_different_message_conflicts() {
    let cases = [
        TokenCase {
            label: "the content changes",
            member: "Content",
            first: Some(json!("once")),
            second: Some(json!("twice")),
        },
        TokenCase {
            label: "the content differs only in case",
            member: "Content",
            first: Some(json!("once")),
            second: Some(json!("Once")),
        },
        TokenCase {
            label: "the message type changes",
            member: "Type",
            first: Some(json!("STANDARD")),
            second: Some(json!("CONTROL")),
        },
        TokenCase {
            label: "the persistence changes",
            member: "Persistence",
            first: Some(json!("PERSISTENT")),
            second: Some(json!("NON_PERSISTENT")),
        },
        TokenCase {
            label: "metadata appears",
            member: "Metadata",
            first: None,
            second: Some(json!("{\"kind\":\"note\"}")),
        },
        TokenCase {
            label: "the metadata changes value",
            member: "Metadata",
            first: Some(json!("{\"kind\":\"note\"}")),
            second: Some(json!("{\"kind\":\"alert\"}")),
        },
        TokenCase {
            label: "the metadata disappears",
            member: "Metadata",
            first: Some(json!("{\"kind\":\"note\"}")),
            second: None,
        },
        TokenCase {
            label: "the content type changes",
            member: "ContentType",
            first: Some(json!("text/plain")),
            second: Some(json!("application/json")),
        },
        TokenCase {
            label: "the content type disappears",
            member: "ContentType",
            first: Some(json!("text/plain")),
            second: None,
        },
        TokenCase {
            label: "a push notification appears",
            member: "PushNotification",
            first: None,
            second: Some(json!({ "Title": "hi", "Body": "there", "Type": "DEFAULT" })),
        },
        TokenCase {
            label: "a push notification changes its type",
            member: "PushNotification",
            first: Some(json!({ "Title": "hi", "Body": "there", "Type": "DEFAULT" })),
            second: Some(json!({ "Title": "hi", "Body": "there", "Type": "VOIP" })),
        },
        TokenCase {
            label: "a push notification disappears",
            member: "PushNotification",
            first: Some(json!({ "Title": "hi", "Body": "there", "Type": "DEFAULT" })),
            second: None,
        },
        TokenCase {
            label: "message attributes appear",
            member: "MessageAttributes",
            first: None,
            second: Some(json!({ "topic": { "StringValues": ["ops"] } })),
        },
        TokenCase {
            label: "a message attribute value changes",
            member: "MessageAttributes",
            first: Some(json!({ "topic": { "StringValues": ["ops"] } })),
            second: Some(json!({ "topic": { "StringValues": ["chat"] } })),
        },
        TokenCase {
            label: "a message attribute is added",
            member: "MessageAttributes",
            first: Some(json!({ "topic": { "StringValues": ["ops"] } })),
            second: Some(json!({
                "topic": { "StringValues": ["ops"] },
                "locale": { "StringValues": ["en"] },
            })),
        },
        TokenCase {
            label: "the message attributes disappear",
            member: "MessageAttributes",
            first: Some(json!({ "topic": { "StringValues": ["ops"] } })),
            second: None,
        },
        TokenCase {
            label: "a target appears",
            member: "Target",
            first: None,
            second: Some(json!([{ "MemberArn": MEMBER }])),
        },
        TokenCase {
            label: "the target changes",
            member: "Target",
            first: Some(json!([{ "MemberArn": MEMBER }])),
            second: Some(json!([{ "MemberArn": BOT }])),
        },
        TokenCase {
            label: "the target disappears",
            member: "Target",
            first: Some(json!([{ "MemberArn": MEMBER }])),
            second: None,
        },
    ];

    let emulator = Emulator::new();
    let channel = emulator
        .channel("send-token-rule", "send-chan", "UNRESTRICTED", "PUBLIC")
        .await;
    // The identities the `Target` rows address belong to the channel, because a target "must
    // be a member of the channel" (`smithy_query(query="doc",
    // shape="SendChannelMessageRequest", member="Target")`) — what each row is about is the
    // token, so every send it makes has to be one the channel would accept.
    for member in [MEMBER, BOT] {
        let added = emulator
            .add_member(CREATOR, &channel, member, "DEFAULT")
            .await;
        assert_eq!(
            added.status, 201,
            "seeding member {member} must answer 201, got {} {:?}",
            added.status, added.body
        );
    }
    let messages_uri = format!("/channels/{}/messages", encode(&channel));
    for (index, case) in cases.iter().enumerate() {
        let base = json!({
            "Content": "once",
            "Type": "STANDARD",
            "Persistence": "PERSISTENT",
            "ClientRequestToken": format!("send-tok-{index}"),
        });
        let first = with_member(&base, case.member, case.first.as_ref());
        let sent = emulator
            .call(CREATOR, "POST", &messages_uri, Some(&first))
            .await;
        assert_eq!(
            sent.status, 201,
            "case {:?}: the first SendChannelMessage must answer 201, got {} {:?}",
            case.label, sent.status, sent.body
        );
        let message_id = sent.body["MessageId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no MessageId, body {:?}", case.label, sent.body))
            .to_string();
        let stored_before = emulator.call(CREATOR, "GET", &messages_uri, None).await;
        // What a later reader sees of the message the FIRST send appended, read through the
        // single-message reader as well as the listing.
        let message_uri = format!("{messages_uri}/{}", encode(&message_id));
        let read_before = emulator.call(CREATOR, "GET", &message_uri, None).await;
        assert_eq!(
            read_before.status, 200,
            "case {:?}: the appended message must be readable, got {} {:?}",
            case.label, read_before.status, read_before.body
        );

        let second = with_member(&base, case.member, case.second.as_ref());
        let reply = emulator
            .call(CREATOR, "POST", &messages_uri, Some(&second))
            .await;
        assert_token_conflict(case.label, &reply);

        let stored_after = emulator.call(CREATOR, "GET", &messages_uri, None).await;
        assert_eq!(
            stored_after.body, stored_before.body,
            "case {:?}: the refused send must append no message and change none",
            case.label
        );
        let read_after = emulator.call(CREATOR, "GET", &message_uri, None).await;
        assert_eq!(
            read_after.body, read_before.body,
            "case {:?}: the refused send must leave the stored message as the first send wrote it",
            case.label
        );
        // The member the second send asked to change still carries what the FIRST request
        // asked for, for every one of them `ChannelMessage` reports
        // (`smithy_query(query="shape", shape="ChannelMessage")`: `Content`, `Metadata`,
        // `Type`, `Persistence`, `ContentType`, `MessageAttributes`, `Target`).
        let reported = read_after.body["ChannelMessage"].get(case.member);
        if let Some(reported) = reported {
            assert_eq!(
                Some(reported),
                case.first.as_ref(),
                "case {:?}: GetChannelMessage reports {reported:?} for {}, not the first request's value",
                case.label,
                case.member
            );
        }

        let replay = emulator
            .call(CREATOR, "POST", &messages_uri, Some(&first))
            .await;
        assert_eq!(
            (replay.status, replay.body["MessageId"].as_str()),
            (201, Some(message_id.as_str())),
            "case {:?}: a replay of the first send must answer 201 with {message_id:?}, got {} {:?}",
            case.label,
            replay.status,
            replay.body
        );
    }
}

/// RULE: what makes two sends the same request is the VALUE each member carries, so a
/// `MessageAttributes` map whose entries arrive in another order is the same request — a map
/// has no order of its own — while a `Target` list reordered is not, because a list's order
/// belongs to its value.
#[tokio::test]
async fn a_send_channel_message_token_reads_a_map_by_value_and_a_list_by_order() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("map-token-rule", "map-chan", "UNRESTRICTED", "PUBLIC")
        .await;
    let messages_uri = format!("/channels/{}/messages", encode(&channel));

    // The same three attributes, written in two orders: one request, so the second send
    // replays the first.
    let ascending = json!({
        "Content": "attributed",
        "Type": "STANDARD",
        "Persistence": "PERSISTENT",
        "ClientRequestToken": "attribute-order",
        "MessageAttributes": {
            "alpha": { "StringValues": ["a"] },
            "beta": { "StringValues": ["b"] },
            "gamma": { "StringValues": ["c"] },
        },
    });
    let descending = json!({
        "Content": "attributed",
        "Type": "STANDARD",
        "Persistence": "PERSISTENT",
        "ClientRequestToken": "attribute-order",
        "MessageAttributes": {
            "gamma": { "StringValues": ["c"] },
            "beta": { "StringValues": ["b"] },
            "alpha": { "StringValues": ["a"] },
        },
    });
    let sent = emulator
        .call(CREATOR, "POST", &messages_uri, Some(&ascending))
        .await;
    assert_eq!(
        sent.status, 201,
        "case {:?}: the first send must answer 201, got {} {:?}",
        "attributes in ascending order", sent.status, sent.body
    );
    let replay = emulator
        .call(CREATOR, "POST", &messages_uri, Some(&descending))
        .await;
    assert_eq!(
        (replay.status, replay.body["MessageId"].as_str()),
        (201, sent.body["MessageId"].as_str()),
        "case {:?}: the same attributes in another order are one request, got {} {:?}",
        "attributes in descending order",
        replay.status,
        replay.body
    );

    // A list's own order IS part of its value, so the same two string values in the other
    // order are a different request.
    let first_values = json!({
        "Content": "ordered",
        "Type": "STANDARD",
        "Persistence": "PERSISTENT",
        "ClientRequestToken": "value-order",
        "MessageAttributes": { "topic": { "StringValues": ["ops", "chat"] } },
    });
    let other_values = json!({
        "Content": "ordered",
        "Type": "STANDARD",
        "Persistence": "PERSISTENT",
        "ClientRequestToken": "value-order",
        "MessageAttributes": { "topic": { "StringValues": ["chat", "ops"] } },
    });
    let sent = emulator
        .call(CREATOR, "POST", &messages_uri, Some(&first_values))
        .await;
    assert_eq!(
        sent.status, 201,
        "case {:?}: the first send must answer 201, got {} {:?}",
        "string values in request order", sent.status, sent.body
    );
    let reply = emulator
        .call(CREATOR, "POST", &messages_uri, Some(&other_values))
        .await;
    assert_token_conflict("string values reordered", &reply);
}

/// RULE: a token stands for the request that PRODUCED a resource, so a create that was
/// refused binds nothing: the same token presented afterwards is served — even carrying a
/// request that differs from the refused one — and only the request that did succeed is
/// what a later presentation of that token is compared against.
///
/// The rows span the ways a `CreateChannelFlow` is refused with nothing written: a
/// `FallbackAction` and an `InvocationType` outside the catalogs the model declares
/// (`smithy_query(query="shape", shape="FallbackAction")`: `CONTINUE` | `ABORT`;
/// `smithy_query(query="shape", shape="InvocationType")`: `ASYNC`), and a `Processors` list
/// past the modelled `ProcessorList len 1..3`.
#[tokio::test]
async fn a_channel_flow_token_a_refused_create_carried_still_stands_for_nothing() {
    // (case, the `Processors` the refused create declares)
    let refused: [(&str, Value); 3] = [
        (
            "a FallbackAction the model does not declare",
            json!([processor("only", 1, "MAYBE", PROCESSOR_LAMBDA)]),
        ),
        (
            "an InvocationType the model does not declare",
            json!([{
                "Name": "only",
                "Configuration": {
                    "Lambda": { "ResourceArn": PROCESSOR_LAMBDA, "InvocationType": "SYNC" },
                },
                "ExecutionOrder": 1,
                "FallbackAction": "ABORT",
            }]),
        ),
        (
            "one processor more than the modelled maximum",
            json!([
                processor("first", 1, "ABORT", PROCESSOR_LAMBDA),
                processor("second", 2, "ABORT", PROCESSOR_LAMBDA),
                processor("third", 3, "ABORT", PROCESSOR_LAMBDA),
                processor("fourth", 3, "ABORT", OTHER_PROCESSOR_LAMBDA),
            ]),
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, processors)) in refused.iter().enumerate() {
        let token = format!("refused-flow-tok-{index}");
        let flows_before = channel_flow_count(&emulator).await;

        let reply = emulator
            .call(
                CREATOR,
                "POST",
                "/channel-flows",
                Some(&json!({
                    "AppInstanceArn": APP_INSTANCE,
                    "Name": "refused",
                    "ClientRequestToken": token,
                    "Processors": processors,
                })),
            )
            .await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: the create must be refused with HTTP 400, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            channel_flow_count(&emulator).await,
            flows_before,
            "case {case:?}: the refused create must mint no channel flow"
        );

        // The SAME token, now carrying a request this service serves and one that asks for
        // a DIFFERENT flow than the refused request did: the refusal left the token standing
        // for nothing, so this is a create rather than the conflict a bound token earns.
        let served = json!({
            "AppInstanceArn": APP_INSTANCE,
            "Name": "served",
            "ClientRequestToken": token,
            "Processors": [processor("only", 1, "ABORT", PROCESSOR_LAMBDA)],
        });
        let created = emulator
            .call(CREATOR, "POST", "/channel-flows", Some(&served))
            .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: a token no created flow stands for must be served, got {} {:?}",
            created.status, created.body
        );
        let arn = created.body["ChannelFlowArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no ChannelFlowArn, body {:?}", created.body))
            .to_string();
        assert_eq!(
            channel_flow_count(&emulator).await,
            flows_before + 1,
            "case {case:?}: the served create must mint exactly one channel flow"
        );

        // From here the token stands for THAT request: replaying it answers with the flow it
        // produced, and the request the refusal carried — now the DIFFERENT one — conflicts.
        let replay = emulator
            .call(CREATOR, "POST", "/channel-flows", Some(&served))
            .await;
        assert_eq!(
            (replay.status, replay.body["ChannelFlowArn"].as_str()),
            (201, Some(arn.as_str())),
            "case {case:?}: a replay must answer 201 with {arn:?}, got {} {:?}",
            replay.status,
            replay.body
        );
        let mut different = served.clone();
        different["Name"] = json!("renamed");
        let conflicted = emulator
            .call(CREATOR, "POST", "/channel-flows", Some(&different))
            .await;
        assert_token_conflict(case, &conflicted);
        assert_eq!(
            channel_flow_count(&emulator).await,
            flows_before + 1,
            "case {case:?}: the conflicting create must mint no second channel flow"
        );
    }
}

/// What happens to the channel flow a remembered token stands for between the create that
/// produced it and the next presentation of that token.
#[derive(Debug)]
enum FlowFate {
    /// Nothing: the flow still reads back exactly as it was created.
    Untouched,
    /// An `UpdateChannelFlow` moves the stored flow ONTO the `Name` and `Processors` the
    /// OTHER request asks for, so the stored resource now matches that request and no
    /// longer matches the one the token stands for.
    UpdatedToTheOtherRequest,
    /// A `DeleteChannelFlow` takes the flow away altogether. What a remembered token is answered
    /// with afterwards follows this service's own reading of the rule — the ledger records the
    /// request, and no operation of the API deletes a record of it — rather than anything the
    /// model states, so this row pins that reading deliberately.
    Deleted,
}

/// RULE: a token stands for the REQUEST it was first carried on, not for the resource as it
/// stands now — so what a later presentation of a remembered `CreateChannelFlow` token is
/// answered with does not depend on the stored flow's present content: a replay of that
/// request still answers with the ARN it first returned, and a different request on the same
/// token is still the modelled `ConflictException`, with neither minting a second flow.
///
/// The rows span what can happen to the flow in between: nothing, an update that moves the
/// stored flow onto the OTHER request's `Name` and `Processors`, and a delete that removes it.
/// The update row is the discriminating one: an implementation that compared the incoming
/// request against the stored record rather than against the remembered request would answer
/// both presentations the other way round — a conflict for the replay and a success for the
/// request the token never stood for.
#[tokio::test]
async fn a_channel_flow_token_answers_from_the_first_request_whatever_becomes_of_the_flow() {
    let fates = [
        FlowFate::Untouched,
        FlowFate::UpdatedToTheOtherRequest,
        FlowFate::Deleted,
    ];

    let emulator = Emulator::new();
    for (index, fate) in fates.iter().enumerate() {
        let token = format!("flow-fate-tok-{index}");
        let first = json!({
            "AppInstanceArn": APP_INSTANCE,
            "Name": "flow-first",
            "ClientRequestToken": token,
            "Processors": [processor("only", 1, "ABORT", PROCESSOR_LAMBDA)],
        });
        // The same token carrying a DIFFERENT request: another name and another processor.
        let other = json!({
            "AppInstanceArn": APP_INSTANCE,
            "Name": "flow-second",
            "ClientRequestToken": token,
            "Processors": [processor("other", 2, "CONTINUE", OTHER_PROCESSOR_LAMBDA)],
        });

        let created = emulator
            .call(CREATOR, "POST", "/channel-flows", Some(&first))
            .await;
        assert_eq!(
            created.status, 201,
            "case {fate:?}: the first CreateChannelFlow must answer 201, got {} {:?}",
            created.status, created.body
        );
        let arn = created.body["ChannelFlowArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {fate:?}: no ChannelFlowArn, body {:?}", created.body))
            .to_string();
        let flow_uri = format!("/channel-flows/{}", encode(&arn));

        match fate {
            FlowFate::Untouched => {}
            FlowFate::UpdatedToTheOtherRequest => {
                let updated = emulator
                    .call(
                        CREATOR,
                        "PUT",
                        &flow_uri,
                        Some(&json!({
                            "Name": other["Name"].clone(),
                            "Processors": other["Processors"].clone(),
                        })),
                    )
                    .await;
                assert_eq!(
                    updated.status, 200,
                    "case {fate:?}: UpdateChannelFlow must answer 200, got {} {:?}",
                    updated.status, updated.body
                );
            }
            FlowFate::Deleted => {
                let deleted = emulator.call(CREATOR, "DELETE", &flow_uri, None).await;
                assert_eq!(
                    deleted.status, 204,
                    "case {fate:?}: DeleteChannelFlow must answer 204, got {} {:?}",
                    deleted.status, deleted.body
                );
            }
        }
        let flows_after_fate = channel_flow_count(&emulator).await;

        let replay = emulator
            .call(CREATOR, "POST", "/channel-flows", Some(&first))
            .await;
        assert_eq!(
            (replay.status, replay.body["ChannelFlowArn"].as_str()),
            (201, Some(arn.as_str())),
            "case {fate:?}: a replay of the first request must answer 201 with {arn:?}, got {} {:?}",
            replay.status,
            replay.body
        );

        let reused = emulator
            .call(CREATOR, "POST", "/channel-flows", Some(&other))
            .await;
        assert_token_conflict(&format!("{fate:?}"), &reused);

        assert_eq!(
            channel_flow_count(&emulator).await,
            flows_after_fate,
            "case {fate:?}: neither the replay nor the conflicting create may change how many \
             channel flows are held"
        );
    }
}

/// What happens to the CHANNEL between the send a remembered `SendChannelMessage` token
/// stands for and the next presentation of that token.
#[derive(Debug, Clone, Copy)]
enum SendFate {
    /// Nothing: the sender still belongs to the channel and so does its target.
    Untouched,
    /// A `CreateChannelBan` puts the SENDER outside the channel.
    SenderBanned,
    /// A `DeleteChannelMembership` takes the SENDER's membership away.
    SenderRemoved,
    /// A `DeleteChannelMembership` takes the TARGET's membership away.
    TargetRemoved,
    /// A `CreateChannelBan` bans the TARGET out of the channel.
    TargetBanned,
}

/// One row of the send-fate table: what becomes of the channel, whether the send addresses a
/// `Target`, and what a send carrying a FRESH token — one the channel remembers no message
/// for — is answered with once that fate has landed.
#[derive(Debug)]
struct SendFateCase {
    label: &'static str,
    fate: SendFate,
    /// Whether the send addresses [`OUTSIDER`] as its `Target`, which puts the
    /// target-must-be-a-member gate in the request's way as well as the write gate.
    targeted: bool,
    /// `(status, error code, Message)` a fresh token earns, and `None` where the request is
    /// still served.
    fresh: Option<(u16, &'static str, &'static str)>,
}

/// RULE: an `@idempotencyToken` stands for the REQUEST it was first carried on, so a
/// presentation of a token the service already holds a result for is answered from that
/// record and not from the resource's present state — which means every gate the first
/// request passed is weighed only for a request the service has NOT seen before. On
/// `SendChannelMessage` that makes a replay answer with the `MessageId`, `Status` and
/// `SubChannelId` of the message the first send appended even where the channel has since
/// moved against the sender or the target, while appending nothing.
///
/// The rows span what can happen to the channel in between, over every gate a send passes:
/// nothing at all, a ban and a membership removal of the SENDER (the write gate,
/// `smithy_query(query="doc", shape="CreateChannelMembershipRequest")` — sending is a
/// member's action), and a removal and a ban of the `Target` (the gate the model's "Must be a
/// member of the channel" states, `smithy_query(query="doc",
/// shape="SendChannelMessageRequest", member="Target")`). Each row also pins the two halves
/// the ordering must NOT weaken: the same token carrying a DIFFERENT message is still the
/// modelled `ConflictException`, and a FRESH token carrying that very request is still
/// refused by the gate the fate raised.
#[tokio::test]
async fn a_send_channel_message_token_answers_from_the_first_request_whatever_becomes_of_the_channel(
) {
    let cases = [
        SendFateCase {
            label: "nothing happens to the channel",
            fate: SendFate::Untouched,
            targeted: false,
            fresh: None,
        },
        SendFateCase {
            label: "the sender is banned from the channel",
            fate: SendFate::SenderBanned,
            targeted: false,
            fresh: Some((403, "ForbiddenException", BANNED)),
        },
        SendFateCase {
            label: "the sender's membership is removed",
            fate: SendFate::SenderRemoved,
            targeted: false,
            fresh: Some((403, "ForbiddenException", INSUFFICIENT_ACCESS)),
        },
        SendFateCase {
            label: "nothing happens to the channel, with a target",
            fate: SendFate::Untouched,
            targeted: true,
            fresh: None,
        },
        SendFateCase {
            label: "the target's membership is removed",
            fate: SendFate::TargetRemoved,
            targeted: true,
            fresh: Some((400, "BadRequestException", TARGET_NOT_A_MEMBER)),
        },
        SendFateCase {
            label: "the target is banned out of the channel",
            fate: SendFate::TargetBanned,
            targeted: true,
            fresh: Some((400, "BadRequestException", TARGET_NOT_A_MEMBER)),
        },
    ];

    let emulator = Emulator::new();
    for (index, case) in cases.iter().enumerate() {
        // A channel of its own per row, because a ban and a removal are not undone between
        // rows and the row after would read another row's channel.
        let channel = emulator
            .channel(
                &format!("send-fate-{index}"),
                &format!("send-fate-chan-{index}"),
                "UNRESTRICTED",
                "PUBLIC",
            )
            .await;
        // The sender and the identity its `Target` addresses both belong to the channel when
        // the FIRST send is made: a target "must be a member of the channel", so every row
        // starts from a send the channel accepts.
        for who in [MEMBER, OUTSIDER] {
            let added = emulator.add_member(CREATOR, &channel, who, "DEFAULT").await;
            assert_eq!(
                added.status, 201,
                "case {:?}: seeding member {who} must answer 201, got {} {:?}",
                case.label, added.status, added.body
            );
        }
        let messages_uri = format!("/channels/{}/messages", encode(&channel));
        let mut request = json!({
            "Content": "sent once",
            "Type": "STANDARD",
            "Persistence": "PERSISTENT",
            "ClientRequestToken": format!("send-fate-tok-{index}"),
        });
        if case.targeted {
            request["Target"] = json!([{ "MemberArn": OUTSIDER }]);
        }

        let sent = emulator
            .call(MEMBER, "POST", &messages_uri, Some(&request))
            .await;
        assert_eq!(
            sent.status, 201,
            "case {:?}: the first SendChannelMessage must answer 201, got {} {:?}",
            case.label, sent.status, sent.body
        );
        let message_id = sent.body["MessageId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no MessageId, body {:?}", case.label, sent.body))
            .to_string();
        // A targeted message is visible to its target and its sender only, so the row that
        // sends one reads the channel back as the SENDER; the rows whose fate falls on the
        // sender send an untargeted message and read it back as the channel's creator.
        let reader = if case.targeted { MEMBER } else { CREATOR };
        let listed_before = emulator.list_messages(reader, &channel).await;
        assert_eq!(
            listed_before.status, 200,
            "case {:?}: ListChannelMessages must answer 200, got {} {:?}",
            case.label, listed_before.status, listed_before.body
        );

        match case.fate {
            SendFate::Untouched => {}
            SendFate::SenderBanned | SendFate::TargetBanned => {
                let who = if matches!(case.fate, SendFate::SenderBanned) {
                    MEMBER
                } else {
                    OUTSIDER
                };
                let banned = emulator.ban(CREATOR, &channel, who).await;
                assert_eq!(
                    banned.status, 201,
                    "case {:?}: CreateChannelBan must answer 201, got {} {:?}",
                    case.label, banned.status, banned.body
                );
            }
            SendFate::SenderRemoved | SendFate::TargetRemoved => {
                let who = if matches!(case.fate, SendFate::SenderRemoved) {
                    MEMBER
                } else {
                    OUTSIDER
                };
                let removed = emulator.remove_member(CREATOR, &channel, who).await;
                assert_eq!(
                    removed.status, 204,
                    "case {:?}: DeleteChannelMembership must answer 204, got {} {:?}",
                    case.label, removed.status, removed.body
                );
            }
        }

        let replay = emulator
            .call(MEMBER, "POST", &messages_uri, Some(&request))
            .await;
        assert_eq!(
            (replay.status, replay.body["MessageId"].as_str()),
            (201, Some(message_id.as_str())),
            "case {:?}: a replay of the first send must answer 201 with {message_id:?}, got {} {:?}",
            case.label,
            replay.status,
            replay.body
        );
        assert_eq!(
            replay.body["Status"], sent.body["Status"],
            "case {:?}: the replay must report the stored message's Status, got {:?}",
            case.label, replay.body
        );
        assert_eq!(
            replay.body["SubChannelId"], sent.body["SubChannelId"],
            "case {:?}: the replay must report the sub-channel the first send placed the \
             message in, got {:?}",
            case.label, replay.body
        );
        let listed_after = emulator.list_messages(reader, &channel).await;
        assert_eq!(
            listed_after.body, listed_before.body,
            "case {:?}: the replay must append no second message and change none",
            case.label
        );

        // The token still stands for ONE request: the same token carrying another message is
        // the modelled conflict rather than the first message or a second one.
        let mut other = request.clone();
        other["Content"] = json!("sent twice");
        let reused = emulator
            .call(MEMBER, "POST", &messages_uri, Some(&other))
            .await;
        assert_token_conflict(case.label, &reused);
        assert_eq!(
            emulator.list_messages(reader, &channel).await.body,
            listed_before.body,
            "case {:?}: the conflicting send must append no message",
            case.label
        );

        // And the gates themselves still stand: the very same request on a token the channel
        // remembers no message for is weighed as the new send it is.
        let mut fresh = request.clone();
        fresh["ClientRequestToken"] = json!(format!("send-fate-fresh-{index}"));
        let attempted = emulator
            .call(MEMBER, "POST", &messages_uri, Some(&fresh))
            .await;
        match case.fresh {
            None => assert_eq!(
                attempted.status, 201,
                "case {:?}: a fresh token on an untouched channel must be served, got {} {:?}",
                case.label, attempted.status, attempted.body
            ),
            Some((status, code, message)) => assert_eq!(
                (
                    attempted.status,
                    attempted.error_code(),
                    attempted.error_message()
                ),
                (status, code, message),
                "case {:?}: a fresh token must still be refused by the gate the fate raised, \
                 got {} {:?}",
                case.label,
                attempted.status,
                attempted.body
            ),
        }
    }
}

/// RULE: the same ordering on an ELASTIC channel, where a send addresses the SUB-CHANNEL its
/// sender's own membership was placed in: a replay is answered from the remembered record —
/// which carries the sub-channel the first send placed the message in — rather than from a
/// placement the channel no longer holds, so a sender whose membership has since been removed
/// still gets its `MessageId` and `SubChannelId` back instead of the refusal a request naming
/// no sub-channel of an elastic channel earns.
#[tokio::test]
async fn a_send_channel_message_token_on_an_elastic_channel_answers_with_its_remembered_sub_channel(
) {
    let emulator = Emulator::new();
    // `MaximumSubChannels` 2 and `TargetMembershipsPerSubChannel` 2, inside the model's own
    // bounds (`smithy_query(query="shape", shape="ElasticChannelConfiguration")`), filled one
    // member past the first sub-channel's target so the channel really holds more than one.
    let channel = elastic_channel(
        &emulator,
        "elastic-send-fate",
        "elastic-send-fate-chan",
        "UNRESTRICTED",
        "PUBLIC",
        Some(configuration(2, 2)),
    )
    .await;
    let senders: Vec<String> = (0..3).map(numbered_member).collect();
    for who in &senders {
        let added = add_elastic_member(&emulator, CREATOR, &channel, who).await;
        assert_eq!(
            added.status, 201,
            "seeding member {who} must answer 201, got {} {:?}",
            added.status, added.body
        );
    }

    let messages_uri = format!("/channels/{}/messages", encode(&channel));
    for (index, sender) in senders.iter().enumerate() {
        let case = format!("the membership of {sender} is removed");
        let request = json!({
            "Content": "sent once",
            "Type": "STANDARD",
            "Persistence": "PERSISTENT",
            "ClientRequestToken": format!("elastic-send-fate-tok-{index}"),
        });
        let sent = emulator
            .call(sender, "POST", &messages_uri, Some(&request))
            .await;
        assert_eq!(
            sent.status, 201,
            "case {case:?}: the first SendChannelMessage must answer 201, got {} {:?}",
            sent.status, sent.body
        );
        let sub_channel = sent.body["SubChannelId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: an elastic send must answer with a SubChannelId, body {:?}", sent.body)
            })
            .to_string();

        let removed = emulator.remove_member(CREATOR, &channel, sender).await;
        assert_eq!(
            removed.status, 204,
            "case {case:?}: DeleteChannelMembership must answer 204, got {} {:?}",
            removed.status, removed.body
        );
        // The removal is what makes the request address no sub-channel any more: the same
        // request on a FRESH token is refused for exactly that reason.
        let mut fresh = request.clone();
        fresh["ClientRequestToken"] = json!(format!("elastic-send-fate-fresh-{index}"));
        let attempted = emulator
            .call(sender, "POST", &messages_uri, Some(&fresh))
            .await;
        assert_eq!(
            (
                attempted.status,
                attempted.error_code(),
                attempted.error_message()
            ),
            (400, "BadRequestException", ELASTIC_SUB_CHANNEL_REQUIRED),
            "case {case:?}: a fresh token must still be refused for naming no sub-channel, got \
             {} {:?}",
            attempted.status,
            attempted.body
        );

        let replay = emulator
            .call(sender, "POST", &messages_uri, Some(&request))
            .await;
        assert_eq!(
            (
                replay.status,
                replay.body["MessageId"].as_str(),
                replay.body["SubChannelId"].as_str()
            ),
            (
                201,
                sent.body["MessageId"].as_str(),
                Some(sub_channel.as_str())
            ),
            "case {case:?}: the replay must answer with the remembered message and its \
             sub-channel, got {} {:?}",
            replay.status,
            replay.body
        );
    }
}
